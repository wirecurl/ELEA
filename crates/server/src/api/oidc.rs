//! Sign-in with an OIDC provider: starting a flow, the provider's answer at the callback, the identities of the
//! signed-in user, and signing in again with one to confirm a session.
//!
//! A flow is bound to the browser that started it by a cookie holding its `state`, so an answer carried to another
//! browser does nothing there.

use std::net::IpAddr;
use std::time::Instant;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{
    ErrorBody, OidcAuthorization, OidcConfirmationStart, OidcInvitationAccept, OidcProviderName, OidcSignIn,
    SignInMethods,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use super::me::last_sign_in_method;
use super::{invitations, user_agent};
use crate::auth::throttle::Key;
use crate::auth::token::{Token, TokenHash};
use crate::auth::{self, Auth, session_cookie_header};
use crate::config::PublicUrl;
use crate::db::oidc::Provider;
use crate::error::Error;
use crate::extract::{Json, Path, Query};
use crate::oidc::{self, Flow, Purpose};
use crate::proxies::ClientAddress;
use crate::state::AppState;
use crate::{db, validate};

/// The cookie that binds a flow to the browser that started it.
const FLOW_COOKIE: &str = "elea_oidc";
const REDIRECT_MAX_LENGTH: usize = 2048;

type WithCookie<T> = (StatusCode, [(HeaderName, HeaderValue); 1], T);

fn provider_not_found() -> Error {
    Error::not_found("oidc_provider_not_found")
}

fn public_url_missing() -> Error {
    Error::conflict("oidc_public_url_missing", "ELEA_PUBLIC_URL must be set for sign-in with a provider")
}

#[utoipa::path(
    get,
    path = "/api/auth/oidc/providers",
    operation_id = "list_oidc_sign_in_providers",
    tag = "auth",
    responses(
        (status = OK, description = "The enabled providers by name; none without `ELEA_PUBLIC_URL`", body = [OidcProviderName]),
    )
)]
pub(super) async fn providers(State(state): State<AppState>) -> Result<axum::Json<Vec<OidcProviderName>>, Error> {
    if state.config().public_url.is_none() {
        return Ok(axum::Json(Vec::new()));
    }
    Ok(axum::Json(state.store().read(|conn| Ok::<_, Error>(db::oidc::enabled(conn)?)).await?))
}

#[utoipa::path(
    post,
    path = "/api/auth/oidc/providers/{id}/sign-in",
    operation_id = "start_oidc_sign_in",
    tag = "auth",
    params(("id" = Uuid, Path, description = "The provider")),
    request_body = OidcSignIn,
    responses(
        (status = OK, description = "Open the URL to sign in at the provider, which sends the browser back to \
          `/api/auth/oidc/callback`; a cookie binds the flow to this browser", body = OidcAuthorization),
        (status = BAD_REQUEST, description = "`invalid_request`, `oidc_issuer_blocked`, `oidc_issuer_mismatch` or \
          `oidc_unsupported`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`oidc_provider_not_found`: unknown or disabled", body = ErrorBody),
        (status = CONFLICT, description = "`oidc_public_url_missing`", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`oidc_unreachable`", body = ErrorBody),
    )
)]
pub(super) async fn start_sign_in(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<OidcSignIn>,
) -> Result<WithCookie<axum::Json<OidcAuthorization>>, Error> {
    if auth::is_cross_site(&headers, state.config().public_url.as_ref()) {
        return Err(Error::origin_not_allowed());
    }
    let redirect = body.redirect.map(|redirect| redirect_path(&redirect)).transpose()?;
    start(&state, id, Purpose::SignIn { redirect }).await
}

#[utoipa::path(
    post,
    path = "/api/me/oidc-identities/{id}",
    operation_id = "start_oidc_link",
    tag = "account",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "The provider")),
    responses(
        (status = OK, description = "Open the URL to sign in at the provider; the identity is linked when it sends \
          the browser back", body = OidcAuthorization),
        (status = BAD_REQUEST, description = "`invalid_request`, `oidc_issuer_blocked`, `oidc_issuer_mismatch` or \
          `oidc_unsupported`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required`: confirm with the password, a passkey or at a linked \
          provider first; `origin_not_allowed`; or `session_required`: apps cannot link", body = ErrorBody),
        (status = NOT_FOUND, description = "`oidc_provider_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`oidc_already_linked` or `oidc_public_url_missing`", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`oidc_unreachable`", body = ErrorBody),
    )
)]
pub(super) async fn start_link(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<WithCookie<axum::Json<OidcAuthorization>>, Error> {
    let session = web_session(&auth)?;
    state.confirmations().require(session, Instant::now())?;
    let user = auth.user;
    if state.store().read(move |conn| Ok::<_, Error>(db::oidc::is_linked(conn, user, id)?)).await? {
        return Err(already_linked());
    }
    start(&state, id, Purpose::Link { user, session }).await
}

#[utoipa::path(
    post,
    path = "/api/me/oidc-identities/{id}/confirmation",
    operation_id = "start_oidc_confirmation",
    tag = "account",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "A provider the account is linked to")),
    request_body = OidcConfirmationStart,
    responses(
        (status = OK, description = "Open the URL to sign in again at the provider; when it sends the browser back with \
          the identity linked to the account, this session may add a passkey, link an identity, set a first password \
          or approve an app's sign-in for five minutes, or with the purpose `hidden` is in the area of what the user hides",
          body = OidcAuthorization),
        (status = BAD_REQUEST, description = "`invalid_request`, `oidc_issuer_blocked`, `oidc_issuer_mismatch` or \
          `oidc_unsupported`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`, or `session_required`: apps confirm with the password",
          body = ErrorBody),
        (status = NOT_FOUND, description = "`oidc_identity_not_found`: the account has no identity at this provider; or \
          `oidc_provider_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`oidc_public_url_missing`", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`oidc_unreachable`", body = ErrorBody),
    )
)]
pub(super) async fn start_confirmation(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Json(body): Json<OidcConfirmationStart>,
) -> Result<WithCookie<axum::Json<OidcAuthorization>>, Error> {
    let session = web_session(&auth)?;
    let redirect = body.redirect.map(|redirect| redirect_path(&redirect)).transpose()?;
    let user = auth.user;
    if !state.store().read(move |conn| Ok::<_, Error>(db::oidc::is_linked(conn, user, id)?)).await? {
        return Err(identity_not_found());
    }
    start(&state, id, Purpose::Confirm { user, session, purpose: body.purpose, redirect }).await
}

/// The web session of the request: flows at a provider run in a browser.
pub(super) fn web_session(auth: &Auth) -> Result<Uuid, Error> {
    auth.session().ok_or_else(|| {
        Error::client(StatusCode::FORBIDDEN, "session_required", "this happens in the web app, not in an app")
    })
}

fn identity_not_found() -> Error {
    Error::not_found("oidc_identity_not_found")
}

#[utoipa::path(
    post,
    path = "/api/invitations/{token}/oidc",
    operation_id = "start_oidc_invitation",
    tag = "invitations",
    params(("token" = String, Path, description = "The token from the invitation link")),
    request_body = OidcInvitationAccept,
    responses(
        (status = OK, description = "Open the URL to sign in at the provider; the account is created with the identity \
          and no password when it sends the browser back", body = OidcAuthorization),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_username`, `invalid_name`, \
          `oidc_issuer_blocked`, `oidc_issuer_mismatch` or `oidc_unsupported`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`invitation_not_found` or `oidc_provider_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`username_taken` or `oidc_public_url_missing`", body = ErrorBody),
        (status = GONE, description = "`invitation_expired` or `invitation_used`", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`oidc_unreachable`", body = ErrorBody),
    )
)]
pub(super) async fn start_invitation(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(body): Json<OidcInvitationAccept>,
) -> Result<WithCookie<axum::Json<OidcAuthorization>>, Error> {
    if auth::is_cross_site(&headers, state.config().public_url.as_ref()) {
        return Err(Error::origin_not_allowed());
    }
    let token = invitations::parse(&token)?;
    let username = validate::username(&body.username)?;
    let name = validate::display_name(&body.name, "invalid_name")?;
    let (hash, wanted, now) = (token.hash(), username.clone(), db::now());
    state
        .store()
        .read(move |conn| {
            invitations::open(db::invitations::find(conn, hash, now)?)?;
            db::users::check_username_free(conn, &wanted)
        })
        .await?;
    start(&state, body.provider_id, Purpose::Invitation { token, username, name }).await
}

fn already_linked() -> Error {
    Error::conflict("oidc_already_linked", "the account has an identity at this provider already")
}

async fn start(
    state: &AppState,
    id: Uuid,
    purpose: Purpose,
) -> Result<WithCookie<axum::Json<OidcAuthorization>>, Error> {
    let public_url = state.config().public_url.as_ref().ok_or_else(public_url_missing)?;
    let provider = enabled_provider(state, id).await?;
    let (url, flow) = state.oidc().start(&provider, public_url, purpose).await?;
    let cookie = flow_cookie(flow.as_str(), oidc::flows::LIFETIME.as_secs(), public_url);
    Ok((StatusCode::OK, [(header::SET_COOKIE, cookie)], axum::Json(OidcAuthorization { url: url.into() })))
}

async fn enabled_provider(state: &AppState, id: Uuid) -> Result<Provider, Error> {
    let provider = state.store().read(move |conn| Ok::<_, Error>(db::oidc::get(conn, id)?)).await?;
    provider.filter(|provider| provider.enabled).ok_or_else(provider_not_found)
}

/// A path of the web app to open after signing in. Anything that could leave the app is refused.
fn redirect_path(value: &str) -> Result<String, Error> {
    let valid = value.starts_with('/')
        && !value.starts_with("//")
        && !value.starts_with("/api/")
        && value.len() <= REDIRECT_MAX_LENGTH
        && !value.chars().any(|c| c == '\\' || c.is_control());
    if valid { Ok(value.to_owned()) } else { Err(Error::invalid_request("the redirect must be a path of the web app")) }
}

/// `path`, a path of the web app, with the query parameter `name` added.
fn with_parameter(path: &str, name: &str, value: &str) -> String {
    let base = url::Url::parse("http://web.app").and_then(|base| base.join(path));
    match base {
        Ok(mut url) => {
            url.query_pairs_mut().append_pair(name, value);
            url[url::Position::BeforePath..].to_owned()
        }
        // Paths come from `redirect_path` or are fixed, so they always join.
        Err(error) => unreachable!("not a path of the web app: {error}"),
    }
}

fn flow_cookie(value: &str, max_age: u64, public_url: &PublicUrl) -> HeaderValue {
    let secure = if public_url.is_secure() { "; Secure" } else { "" };
    let cookie = format!(
        "{FLOW_COOKIE}={value}; Path={}; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}",
        oidc::CALLBACK_PATH
    );
    match HeaderValue::try_from(cookie) {
        Ok(header) => header,
        // The value is a base64url token or empty and the rest is fixed text, so the header is always valid.
        Err(error) => unreachable!("invalid cookie header: {error}"),
    }
}

/// What the provider sends back. Providers add parameters of their own, which are ignored.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct Answer {
    /// Names the flow.
    state: Option<String>,
    /// The authorization code, when the person signed in.
    code: Option<String>,
    /// Why the provider did not sign the person in.
    error: Option<String>,
    /// The issuer, from providers that send it (RFC 9207).
    iss: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/auth/oidc/callback",
    operation_id = "finish_oidc",
    tag = "auth",
    params(Answer),
    responses(
        (status = SEE_OTHER, description = "Back to the web app. Signed in, also with a new account from an \
          invitation: to the page the sign-in asked for with the session cookie set; linked: to \
          `/account?oidc=linked`; confirmed: to `/account?oidc=confirmed`. Otherwise to the sign-in, account or invitation \
          page, the latter with `username` and `name` again, and `oidcError` set to `oidc_flow_expired`, `oidc_denied`, \
          `oidc_failed`, `oidc_identity_unknown`, `oidc_identity_taken`, `oidc_identity_mismatch`, \
          `oidc_already_linked`, `oidc_provider_not_found`, \
          `oidc_unreachable`, `username_taken`, `invitation_expired`, `invitation_used`, `unauthenticated`, \
          `too_many_attempts` or `internal`"),
    )
)]
pub(super) async fn callback(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Query(answer): Query<Answer>,
) -> Response {
    let public_url = state.config().public_url.as_ref();
    let bound = cookie(&headers, FLOW_COOKIE);
    let flow = answer
        .state
        .as_deref()
        .filter(|state| !state.is_empty() && bound.as_deref() == Some(*state))
        .and_then(|flow| state.oidc().flows().take(flow, Instant::now()));
    let back = flow.as_ref().map_or(Back::SignIn { redirect: None }, |flow| Back::of(&flow.purpose));
    let mut response = match finish(&state, client, &headers, answer, flow).await {
        Ok(Landing::SignedIn { redirect, session }) => {
            let mut response = see_other(&redirect.unwrap_or_else(|| "/".to_owned()));
            response.headers_mut().append(header::SET_COOKIE, session_cookie_header(&session, public_url));
            response
        }
        Ok(Landing::Linked) => see_other("/account?oidc=linked"),
        Ok(Landing::Confirmed { redirect }) => {
            see_other(&with_parameter(redirect.as_deref().unwrap_or("/account"), "oidc", "confirmed"))
        }
        Err(error) => {
            let code = match &error {
                Error::Client { code, message, .. } => {
                    tracing::warn!(code, reason = %message, "a sign-in with an OIDC provider failed");
                    *code
                }
                Error::TooManyAttempts { .. } => "too_many_attempts",
                Error::TooManyFiles => "too_many_files",
                Error::Assets { code, .. } => code,
                Error::InsufficientStorage => "insufficient_storage",
                Error::OriginalsAway => "originals_unavailable",
                Error::Internal(cause) => {
                    tracing::error!(error = %cause, "a sign-in with an OIDC provider failed");
                    "internal"
                }
            };
            see_other(&back.location(code))
        }
    };
    if let Some(public_url) = public_url {
        response.headers_mut().append(header::SET_COOKIE, flow_cookie("", 0, public_url));
    }
    response
}

fn see_other(location: &str) -> Response {
    match HeaderValue::try_from(location) {
        Ok(location) => (StatusCode::SEE_OTHER, [(header::LOCATION, location)]).into_response(),
        // Locations are fixed paths or a redirect checked by `redirect_path`, which has no control characters.
        Err(error) => unreachable!("invalid location: {error}"),
    }
}

/// Where a flow ends well.
enum Landing {
    SignedIn { redirect: Option<String>, session: Token },
    Linked,
    Confirmed { redirect: Option<String> },
}

/// The page that shows why a flow failed.
enum Back {
    SignIn {
        redirect: Option<String>,
    },
    Account,
    /// The page a confirmation came from.
    Confirmation {
        redirect: Option<String>,
    },
    /// The invitation page, with the form filled in again.
    Invitation {
        token: Token,
        username: String,
        name: String,
    },
}

impl Back {
    fn of(purpose: &Purpose) -> Self {
        match purpose {
            Purpose::SignIn { redirect } => Self::SignIn { redirect: redirect.clone() },
            Purpose::Link { .. } => Self::Account,
            Purpose::Confirm { redirect, .. } => Self::Confirmation { redirect: redirect.clone() },
            Purpose::Invitation { token, username, name } => {
                Self::Invitation { token: token.clone(), username: username.clone(), name: name.clone() }
            }
        }
    }

    fn location(&self, code: &str) -> String {
        let query =
            |pairs: &[(&str, &str)]| url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish();
        match self {
            Self::SignIn { redirect: Some(redirect) } => {
                format!("/sign-in?{}", query(&[("oidcError", code), ("redirect", redirect)]))
            }
            Self::SignIn { redirect: None } => format!("/sign-in?{}", query(&[("oidcError", code)])),
            Self::Account => format!("/account?{}", query(&[("oidcError", code)])),
            Self::Confirmation { redirect } => {
                with_parameter(redirect.as_deref().unwrap_or("/account"), "oidcError", code)
            }
            Self::Invitation { token, username, name } => format!(
                "/invite/{}?{}",
                token.as_str(),
                query(&[("oidcError", code), ("username", username), ("name", name)])
            ),
        }
    }
}

/// Completes the `flow` the answer belongs to, if it found one.
async fn finish(
    state: &AppState,
    client: IpAddr,
    headers: &HeaderMap,
    answer: Answer,
    flow: Option<Flow>,
) -> Result<Landing, Error> {
    let keys = [Key::address(client)];
    state.throttle().attempt(&keys, Instant::now()).map_err(|retry_after| Error::TooManyAttempts { retry_after })?;
    let flow = flow.ok_or_else(|| {
        Error::client(StatusCode::BAD_REQUEST, "oidc_flow_expired", "no sign-in waits for this answer")
    })?;
    let landing = complete(state, headers, answer, &flow).await?;
    state.throttle().succeeded(&keys);
    Ok(landing)
}

async fn complete(state: &AppState, headers: &HeaderMap, answer: Answer, flow: &Flow) -> Result<Landing, Error> {
    let failed = |message: &'static str| Error::client(StatusCode::BAD_REQUEST, "oidc_failed", message);
    if answer.error.is_some() {
        return Err(Error::client(StatusCode::BAD_REQUEST, "oidc_denied", "the provider did not sign the person in"));
    }
    let public_url = state.config().public_url.as_ref().ok_or_else(public_url_missing)?;
    let provider = enabled_provider(state, flow.provider).await?;
    if answer.iss.as_ref().is_some_and(|iss| *iss != provider.issuer) {
        return Err(failed("the answer names another issuer"));
    }
    let code = answer.code.filter(|code| !code.is_empty()).ok_or_else(|| failed("the answer has no code"))?;
    let subject = state.oidc().finish(&provider, state.secrets(), public_url, flow, &code).await?;
    let provider = provider.id;
    let now = db::now();
    match &flow.purpose {
        Purpose::SignIn { redirect } => {
            let session = Token::generate().map_err(Error::internal)?;
            let hash = session.hash();
            let user_agent = user_agent(headers);
            state
                .store()
                .write(move |tx| {
                    let Some((user, false)) = db::oidc::user_of(tx, provider, &subject)? else {
                        return Err(identity_unknown());
                    };
                    db::sessions::create(tx, hash, user, user_agent.as_deref(), now)?;
                    Ok(())
                })
                .await?;
            Ok(Landing::SignedIn { redirect: redirect.clone(), session })
        }
        &Purpose::Link { user, session } => {
            let current = auth::session_cookie(headers).map(|token| token.hash());
            state
                .store()
                .write(move |tx| {
                    check_session(tx, current, user, session, now)?;
                    match db::oidc::user_of(tx, provider, &subject)? {
                        Some((owner, _)) if owner == user => return Ok(()),
                        Some(_) => return Err(identity_taken()),
                        None => {}
                    }
                    if db::oidc::is_linked(tx, user, provider)? {
                        return Err(already_linked());
                    }
                    db::oidc::link(tx, provider, &subject, user, now)?;
                    Ok(())
                })
                .await?;
            Ok(Landing::Linked)
        }
        Purpose::Invitation { token, username, name } => {
            let session = Token::generate().map_err(Error::internal)?;
            let (invitation, hash) = (token.hash(), session.hash());
            let (username, name, user_agent) = (username.clone(), name.clone(), user_agent(headers));
            state
                .store()
                .write(move |tx| {
                    if db::oidc::user_of(tx, provider, &subject)?.is_some() {
                        return Err(identity_taken());
                    }
                    let user = invitations::create_account(tx, invitation, &username, &name, None, now)?;
                    db::oidc::link(tx, provider, &subject, user, now)?;
                    db::sessions::create(tx, hash, user, user_agent.as_deref(), now)?;
                    Ok(())
                })
                .await?;
            Ok(Landing::SignedIn { redirect: None, session })
        }
        Purpose::Confirm { user, session, purpose, redirect } => {
            let (user, session) = (*user, *session);
            let current = auth::session_cookie(headers).map(|token| token.hash());
            state
                .store()
                .read(move |conn| {
                    check_session(conn, current, user, session, now)?;
                    match db::oidc::user_of(conn, provider, &subject)? {
                        Some((owner, _)) if owner == user => Ok(()),
                        _ => Err(Error::client(
                            StatusCode::FORBIDDEN,
                            "oidc_identity_mismatch",
                            "the person signed in at the provider with an identity not linked to this account",
                        )),
                    }
                })
                .await?;
            state.confirmations().confirm(session, *purpose, Instant::now());
            Ok(Landing::Confirmed { redirect: redirect.clone() })
        }
    }
}

/// Refuses unless the browser still sends the live session `session` of `user` that started the flow.
fn check_session(
    conn: &rusqlite::Connection,
    current: Option<TokenHash>,
    user: Uuid,
    session: Uuid,
    now: i64,
) -> Result<(), Error> {
    let live = match current {
        Some(hash) => db::sessions::find_live(conn, hash, now)?,
        None => None,
    };
    if live.is_some_and(|live| live.id == session && live.user == user) {
        Ok(())
    } else {
        Err(Error::unauthenticated())
    }
}

fn identity_unknown() -> Error {
    Error::client(StatusCode::UNAUTHORIZED, "oidc_identity_unknown", "no enabled account is linked to the identity")
}

fn identity_taken() -> Error {
    Error::conflict("oidc_identity_taken", "the identity is linked to another account")
}

/// The value of the cookie `name`.
fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

#[utoipa::path(
    get,
    path = "/api/me/sign-in-methods",
    operation_id = "show_sign_in_methods",
    tag = "account",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Whether the account has a password, and its identities at providers", body = SignInMethods),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn sign_in_methods(
    State(state): State<AppState>,
    auth: Auth,
) -> Result<axum::Json<SignInMethods>, Error> {
    let user = auth.user;
    let methods = state
        .store()
        .read(move |conn| {
            let password = db::users::has_password(conn, user)?.ok_or_else(Error::unauthenticated)?;
            Ok::<_, Error>(SignInMethods { password, identities: db::oidc::identities(conn, user)? })
        })
        .await?;
    Ok(axum::Json(methods))
}

#[utoipa::path(
    delete,
    path = "/api/me/oidc-identities/{id}",
    operation_id = "unlink_oidc_identity",
    tag = "account",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The provider")),
    responses(
        (status = NO_CONTENT, description = "The identity no longer signs in as the user"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`oidc_identity_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`last_sign_in_method`: the account could not sign in without it, with \
          no password, passkey or identity at another enabled provider", body = ErrorBody),
    )
)]
pub(super) async fn unlink(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    let user = auth.user;
    state
        .store()
        .write(move |tx| {
            if !db::oidc::unlink(tx, user, id)? {
                return Err(identity_not_found());
            }
            if !db::users::can_sign_in(tx, user)? {
                return Err(last_sign_in_method());
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;
