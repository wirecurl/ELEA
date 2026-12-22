//! Who is asking: web sessions in a cookie, device tokens in the `Authorization` header, and the checks around them.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, header};
use rusqlite::Connection;
use uuid::Uuid;

use crate::config::PublicUrl;
use crate::db;
use crate::error::Error;
use crate::state::AppState;
use token::Token;

pub mod app_sign_in;
pub mod confirmation;
mod expiring;
pub mod passkey;
pub mod password;
pub mod throttle;
pub mod token;

/// The cookie that carries a web session's token.
pub const SESSION_COOKIE: &str = "elea_session";
/// The cookie outlives any session; the server ends idle sessions after [`db::sessions::IDLE_LIFETIME`]. 400 days is
/// the longest browsers keep a cookie.
const COOKIE_MAX_AGE: i64 = 400 * 24 * 60 * 60;
/// `last_used_at` and `last_seen_at` are written at most this often, not on every request.
const TOUCH_INTERVAL: i64 = 15 * 60;

/// The authenticated user of a request. Rejects requests without a valid session or device token with 401.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Auth {
    pub user: Uuid,
    pub is_admin: bool,
    pub credential: Credential,
}

/// How a request was authenticated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credential {
    Session(Uuid),
    Device(Uuid),
}

impl Credential {
    /// Whether the session has not run out or the device is not revoked, and the user is enabled.
    pub fn is_live(self, conn: &Connection, now: i64) -> rusqlite::Result<bool> {
        match self {
            Self::Session(id) => db::sessions::is_live(conn, id, now),
            Self::Device(id) => db::devices::is_live(conn, id),
        }
    }
}

impl Auth {
    /// The device the request comes from, when an app sent it.
    pub fn device(&self) -> Option<Uuid> {
        match self.credential {
            Credential::Device(id) => Some(id),
            Credential::Session(_) => None,
        }
    }

    /// The web session the request comes from, when a browser sent it.
    pub fn session(&self) -> Option<Uuid> {
        match self.credential {
            Credential::Session(id) => Some(id),
            Credential::Device(_) => None,
        }
    }

    /// The session or device the request comes from.
    pub fn credential_id(&self) -> Uuid {
        match self.credential {
            Credential::Session(id) | Credential::Device(id) => id,
        }
    }
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Error> {
        // A bearer token is never sent by a browser on its own, so it needs no origin check.
        if let Some(authorization) = parts.headers.get(header::AUTHORIZATION) {
            let token = bearer(authorization).ok_or_else(Error::unauthenticated)?;
            return device(state, &token).await;
        }
        let token = session_cookie(&parts.headers).ok_or_else(Error::unauthenticated)?;
        // Browsers send the cookie with requests other sites start, so only the server's own pages may change state.
        if !matches!(parts.method, Method::GET | Method::HEAD)
            && !is_same_origin(&parts.headers, state.config().public_url.as_ref())
        {
            return Err(Error::origin_not_allowed());
        }
        let now = db::now();
        let hash = token.hash();
        let session = state
            .store()
            .read(move |conn| Ok::<_, Error>(db::sessions::find_live(conn, hash, now)?))
            .await?
            .ok_or_else(Error::unauthenticated)?;
        if now - session.last_used_at >= TOUCH_INTERVAL {
            state.store().write(move |tx| Ok::<_, Error>(db::sessions::touch(tx, session.id, now)?)).await?;
        }
        Ok(Self { user: session.user, is_admin: session.is_admin, credential: Credential::Session(session.id) })
    }
}

/// An authenticated admin. Rejects other users with 403.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Admin(pub Auth);

impl FromRequestParts<AppState> for Admin {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Error> {
        let auth = Auth::from_request_parts(parts, state).await?;
        if auth.is_admin { Ok(Self(auth)) } else { Err(Error::forbidden()) }
    }
}

async fn device(state: &AppState, token: &Token) -> Result<Auth, Error> {
    let now = db::now();
    let hash = token.hash();
    let device = state
        .store()
        .read(move |conn| Ok::<_, Error>(db::devices::find_live(conn, hash)?))
        .await?
        .ok_or_else(Error::unauthenticated)?;
    if now - device.last_seen_at >= TOUCH_INTERVAL {
        state.store().write(move |tx| Ok::<_, Error>(db::devices::touch(tx, device.id, now)?)).await?;
    }
    Ok(Auth { user: device.user, is_admin: device.is_admin, credential: Credential::Device(device.id) })
}

/// The token of an `Authorization: Bearer` header.
fn bearer(value: &HeaderValue) -> Option<Token> {
    let (scheme, token) = value.to_str().ok()?.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") { Token::parse(token.trim()) } else { None }
}

/// The session token from the `Cookie` header, if it carries a well-formed one.
pub fn session_cookie(headers: &HeaderMap) -> Option<Token> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == SESSION_COOKIE)
        .and_then(|(_, value)| Token::parse(value))
}

/// The `Set-Cookie` value that starts a session.
pub fn session_cookie_header(token: &Token, public_url: Option<&PublicUrl>) -> HeaderValue {
    cookie_header(token.as_str(), COOKIE_MAX_AGE, public_url)
}

/// The `Set-Cookie` value that removes the session cookie.
pub fn cleared_session_cookie_header(public_url: Option<&PublicUrl>) -> HeaderValue {
    cookie_header("", 0, public_url)
}

fn cookie_header(value: &str, max_age: i64, public_url: Option<&PublicUrl>) -> HeaderValue {
    let secure = if public_url.is_some_and(PublicUrl::is_secure) { "; Secure" } else { "" };
    let cookie = format!("{SESSION_COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}");
    match HeaderValue::try_from(cookie) {
        Ok(header) => header,
        // Tokens are base64url and the rest is fixed text, so the value is always a valid header.
        Err(error) => unreachable!("invalid cookie header: {error}"),
    }
}

/// Whether the request comes from a page of this server: its `Origin` is the public URL's or matches the `Host`
/// header, or, without an `Origin`, the browser marks it `Sec-Fetch-Site: same-origin`.
pub fn is_same_origin(headers: &HeaderMap, public_url: Option<&PublicUrl>) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return headers.get("sec-fetch-site").is_some_and(|site| site == "same-origin");
    };
    let Some(origin) = origin.to_str().ok().and_then(|origin| PublicUrl::parse(origin).ok()) else {
        return false;
    };
    if public_url.is_some_and(|public_url| public_url == &origin) {
        return true;
    }
    let scheme = if origin.is_secure() { "https" } else { "http" };
    headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .and_then(|host| PublicUrl::parse(&format!("{scheme}://{host}")).ok())
        .is_some_and(|host| host == origin)
}

/// Whether a browser marks the request as started by another site. Requests that create a session reject those, so
/// no other site can sign a visitor in to an account of its choosing.
pub fn is_cross_site(headers: &HeaderMap, public_url: Option<&PublicUrl>) -> bool {
    let foreign_fetch = headers.get("sec-fetch-site").is_some_and(|site| site != "same-origin" && site != "none");
    foreign_fetch || (headers.contains_key(header::ORIGIN) && !is_same_origin(headers, public_url))
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, header};

    use super::{SESSION_COOKIE, Token, is_cross_site, is_same_origin, session_cookie, session_cookie_header};
    use crate::config::PublicUrl;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|&(name, value)| (name.parse().expect("name"), HeaderValue::from_str(value).expect("value")))
            .collect()
    }

    fn public(url: &str) -> PublicUrl {
        PublicUrl::parse(url).expect("valid URL")
    }

    #[test]
    fn finds_the_session_cookie_among_others() {
        let token = Token::generate().expect("token");
        let cookie = format!("theme=dark; {SESSION_COOKIE}={}; other=1", token.as_str());

        assert_eq!(session_cookie(&headers(&[("cookie", &cookie)])), Some(token.clone()));
        assert_eq!(session_cookie(&headers(&[("cookie", "theme=dark")])), None);
        assert_eq!(session_cookie(&headers(&[("cookie", &format!("{SESSION_COOKIE}=garbage"))])), None);
        assert_eq!(session_cookie(&HeaderMap::new()), None);
    }

    #[test]
    fn the_cookie_is_http_only_lax_and_secure_behind_tls() {
        let token = Token::generate().expect("token");

        let plain = session_cookie_header(&token, None);
        assert_eq!(
            plain.to_str().expect("ASCII"),
            format!("{SESSION_COOKIE}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=34560000", token.as_str())
        );
        let http = session_cookie_header(&token, Some(&public("http://photos.lan")));
        assert!(!http.to_str().expect("ASCII").contains("Secure"));
        let https = session_cookie_header(&token, Some(&public("https://photos.example.org")));
        assert!(https.to_str().expect("ASCII").ends_with("; Secure"));
    }

    #[test]
    fn same_origin_accepts_the_public_url_or_the_host() {
        let configured = public("https://photos.example.org");

        assert!(is_same_origin(&headers(&[("origin", "https://photos.example.org")]), Some(&configured)));
        assert!(is_same_origin(&headers(&[("origin", "https://PHOTOS.example.org:443")]), Some(&configured)));
        assert!(is_same_origin(&headers(&[("origin", "http://localhost:5470"), ("host", "localhost:5470")]), None));
        assert!(is_same_origin(
            &headers(&[("origin", "http://100.64.0.1:8470"), ("host", "100.64.0.1:8470")]),
            Some(&configured)
        ));
        assert!(is_same_origin(&headers(&[("sec-fetch-site", "same-origin")]), None));
    }

    #[test]
    fn same_origin_rejects_other_sites_and_missing_evidence() {
        let configured = public("https://photos.example.org");

        for pairs in [
            &[("origin", "https://evil.example"), ("host", "photos.example.org")][..],
            &[("origin", "http://photos.example.org"), ("host", "photos.example.org:443")],
            &[("origin", "https://photos.example.org.evil.example")],
            &[("origin", "null"), ("host", "photos.example.org")],
            &[("sec-fetch-site", "same-site")],
            &[("sec-fetch-site", "cross-site")],
            &[("host", "photos.example.org")],
            &[],
        ] {
            assert!(!is_same_origin(&headers(pairs), Some(&configured)), "{pairs:?}");
        }
    }

    #[test]
    fn cross_site_needs_positive_evidence() {
        let configured = public("https://photos.example.org");

        assert!(!is_cross_site(&HeaderMap::new(), Some(&configured)), "apps send neither header");
        assert!(!is_cross_site(&headers(&[("origin", "https://photos.example.org")]), Some(&configured)));
        assert!(!is_cross_site(&headers(&[("sec-fetch-site", "none")]), Some(&configured)));
        assert!(is_cross_site(&headers(&[("origin", "https://evil.example")]), Some(&configured)));
        assert!(is_cross_site(&headers(&[("sec-fetch-site", "cross-site")]), Some(&configured)));
        assert!(is_cross_site(&headers(&[(header::ORIGIN.as_str(), "null")]), Some(&configured)));
    }
}
