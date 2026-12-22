//! Apps sign in through the system browser (RFC 8252): the app opens a page of the web app, the person signs in there
//! and approves, and the browser brings a one-time code to the app's loopback address. The app trades the code and its
//! PKCE verifier (RFC 7636, S256) for a device token.
//!
//! Requests and codes live in memory, each found by the SHA-256 of its token; a restart drops sign-ins in progress.

use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

use base64ct::{Base64UrlUnpadded, Encoding};
use elea_protocol::DevicePlatform;
use sha2::{Digest, Sha256};
use url::{Host, Url};
use uuid::Uuid;

use super::expiring::Expiring;
use super::token::{Token, TokenHash};

/// How long a person has in the browser to sign in and approve.
pub const REQUEST_LIFETIME: Duration = Duration::from_secs(10 * 60);
/// The browser hands the code to the app at once, and the app trades it right away.
pub const CODE_LIFETIME: Duration = Duration::from_secs(60);
/// Anyone may start a sign-in, so the table is bounded; the oldest request gives way.
const MOST_REQUESTS: usize = 1_000;
/// Codes come only from approvals by signed-in users.
const MOST_CODES: usize = 1_000;
const REDIRECT_MAX_LENGTH: usize = 2048;
const STATE_MAX_LENGTH: usize = 256;

/// Where the browser brings the code back to the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectUri(Url);

impl RedirectUri {
    /// Accepts a loopback IP literal with a port, where a desktop app listens (RFC 8252, 7.3); `localhost` could
    /// resolve elsewhere. No query or fragment, so the code and `state` are the only parameters the app gets.
    pub fn parse(value: &str) -> Option<Self> {
        if value.len() > REDIRECT_MAX_LENGTH {
            return None;
        }
        let url = Url::parse(value).ok()?;
        let loopback = match url.host()? {
            Host::Ipv4(ip) => ip == Ipv4Addr::LOCALHOST,
            Host::Ipv6(ip) => ip == Ipv6Addr::LOCALHOST,
            Host::Domain(_) => false,
        };
        let valid = url.scheme() == "http"
            && loopback
            && url.port().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none();
        valid.then_some(Self(url))
    }

    /// The URI with `pairs` as its query.
    pub fn with(&self, pairs: &[(&str, &str)]) -> String {
        let mut url = self.0.clone();
        url.query_pairs_mut().extend_pairs(pairs);
        url.into()
    }
}

/// The app's opaque value, returned unchanged with the code: 1 to 256 visible ASCII characters.
pub fn valid_state(value: &str) -> bool {
    (1..=STATE_MAX_LENGTH).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The PKCE challenge: the SHA-256 of the app's code verifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Challenge([u8; 32]);

impl Challenge {
    /// Accepts the unpadded base64url of 32 bytes.
    pub fn parse(value: &str) -> Option<Self> {
        let mut bytes = [0; 32];
        let decoded = Base64UrlUnpadded::decode(value, &mut bytes).ok()?;
        (decoded.len() == bytes.len()).then_some(Self(bytes))
    }

    /// Whether `verifier`, 43 to 128 unreserved characters (RFC 7636, 4.1), is the one the challenge was made from.
    pub fn verifies(&self, verifier: &str) -> bool {
        let well_formed = (43..=128).contains(&verifier.len())
            && verifier.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte));
        well_formed && Sha256::digest(verifier.as_bytes()).as_slice() == self.0
    }
}

/// A sign-in an app started, waiting for the person in the browser.
#[derive(Clone)]
pub struct Request {
    pub redirect: RedirectUri,
    pub state: String,
    pub challenge: Challenge,
    pub device_name: String,
    pub platform: DevicePlatform,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("device_name", &self.device_name)
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

/// An approved sign-in, waiting for the app to trade its code.
#[derive(Debug, Clone)]
pub struct Grant {
    pub user: Uuid,
    pub challenge: Challenge,
    pub device_name: String,
    pub platform: DevicePlatform,
}

/// The sign-ins of apps in progress.
#[derive(Debug)]
pub struct AppSignIns {
    requests: Expiring<TokenHash, Request>,
    codes: Expiring<TokenHash, Grant>,
}

impl Default for AppSignIns {
    fn default() -> Self {
        Self {
            requests: Expiring::new(MOST_REQUESTS, REQUEST_LIFETIME),
            codes: Expiring::new(MOST_CODES, CODE_LIFETIME),
        }
    }
}

impl AppSignIns {
    /// Keeps `request` and returns the token the browser's page names it by.
    pub fn start(&self, request: Request, now: Instant) -> Result<Token, getrandom::Error> {
        let id = Token::generate()?;
        self.requests.insert(id.hash(), request, now);
        Ok(id)
    }

    /// The request `id` names, while it waits.
    pub fn request(&self, id: &Token, now: Instant) -> Option<Request> {
        self.requests.get(id.hash(), now)
    }

    /// Ends the request `id` names; it is answered once.
    pub fn take(&self, id: &Token, now: Instant) -> Option<Request> {
        self.requests.take(id.hash(), now)
    }

    /// Keeps `grant` and returns the code that redeems it.
    pub fn grant(&self, grant: Grant, now: Instant) -> Result<Token, getrandom::Error> {
        let code = Token::generate()?;
        self.codes.insert(code.hash(), grant, now);
        Ok(code)
    }

    /// The grant of `code`, which works once.
    pub fn redeem(&self, code: &Token, now: Instant) -> Option<Grant> {
        self.codes.take(code.hash(), now)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use base64ct::{Base64UrlUnpadded, Encoding};
    use elea_protocol::DevicePlatform;
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    use super::{AppSignIns, CODE_LIFETIME, Challenge, Grant, REQUEST_LIFETIME, RedirectUri, Request, valid_state};
    use crate::auth::token::Token;

    const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

    fn challenge() -> Challenge {
        Challenge::parse(&Base64UrlUnpadded::encode_string(&Sha256::digest(VERIFIER))).expect("a challenge")
    }

    fn request() -> Request {
        Request {
            redirect: RedirectUri::parse("http://127.0.0.1:49152/callback").expect("loopback"),
            state: "state".to_owned(),
            challenge: challenge(),
            device_name: "Anna's laptop".to_owned(),
            platform: DevicePlatform::Linux,
        }
    }

    #[test]
    fn redirects_go_to_a_loopback_port_only() {
        for valid in ["http://127.0.0.1:49152/callback", "http://[::1]:8080/", "http://127.0.0.1:1"] {
            assert!(RedirectUri::parse(valid).is_some(), "{valid}");
        }
        for invalid in [
            "https://127.0.0.1:49152/callback",
            "http://localhost:49152/callback",
            "http://127.0.0.2:49152/callback",
            "http://192.168.1.10:49152/callback",
            "http://photos.example.org:49152/callback",
            "http://127.0.0.1/callback",
            "http://127.0.0.1:80/callback",
            "http://user@127.0.0.1:49152/callback",
            "http://127.0.0.1:49152/callback?next=1",
            "http://127.0.0.1:49152/callback#",
            "elea://callback",
            "/callback",
            "",
        ] {
            assert!(RedirectUri::parse(invalid).is_none(), "{invalid}");
        }
        let long = format!("http://127.0.0.1:49152/{}", "a".repeat(2048));
        assert!(RedirectUri::parse(&long).is_none());
    }

    #[test]
    fn the_answer_carries_its_parameters_encoded() {
        let redirect = RedirectUri::parse("http://[::1]:49152/callback").expect("loopback");

        assert_eq!(
            redirect.with(&[("code", "abc"), ("state", "a b&c")]),
            "http://[::1]:49152/callback?code=abc&state=a+b%26c"
        );
    }

    #[test]
    fn states_are_short_visible_ascii() {
        assert!(valid_state("x"));
        assert!(valid_state(&"~".repeat(256)));
        for invalid in ["", " ", "a b", "ä", "a\n", &"a".repeat(257)] {
            assert!(!valid_state(invalid), "{invalid:?}");
        }
    }

    #[test]
    fn the_challenge_checks_the_verifier() {
        // The example of RFC 7636, appendix B.
        assert_eq!(Challenge::parse("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"), Some(challenge()));
        assert!(challenge().verifies(VERIFIER));
        assert!(!challenge().verifies(&VERIFIER.replace('d', "e")));
        assert!(!challenge().verifies(&VERIFIER[..42]), "too short");
        assert!(!challenge().verifies(""));

        let long = "a".repeat(128);
        let of_long = Challenge::parse(&Base64UrlUnpadded::encode_string(&Sha256::digest(&long))).expect("challenge");
        assert!(of_long.verifies(&long));
        let too_long = "a".repeat(129);
        let of_too_long =
            Challenge::parse(&Base64UrlUnpadded::encode_string(&Sha256::digest(&too_long))).expect("challenge");
        assert!(!of_too_long.verifies(&too_long));
        let odd = "a+".repeat(22);
        let of_odd = Challenge::parse(&Base64UrlUnpadded::encode_string(&Sha256::digest(&odd))).expect("challenge");
        assert!(!of_odd.verifies(&odd), "outside the unreserved characters");

        for invalid in
            ["", "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-c", "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM="]
        {
            assert_eq!(Challenge::parse(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn a_request_waits_until_taken_or_expired() {
        let sign_ins = AppSignIns::default();
        let now = Instant::now();
        let id = sign_ins.start(request(), now).expect("started");

        assert!(sign_ins.request(&id, now).is_some());
        assert!(sign_ins.request(&id, now + REQUEST_LIFETIME).is_none(), "expired");
        assert!(sign_ins.take(&id, now).is_some());
        assert!(sign_ins.take(&id, now).is_none(), "answered once");
        assert!(sign_ins.request(&Token::generate().expect("token"), now).is_none());
    }

    #[test]
    fn a_code_works_once_and_briefly() {
        let sign_ins = AppSignIns::default();
        let now = Instant::now();
        let grant = || Grant {
            user: Uuid::now_v7(),
            challenge: challenge(),
            device_name: "Anna's laptop".to_owned(),
            platform: DevicePlatform::Linux,
        };
        let code = sign_ins.grant(grant(), now).expect("granted");
        let late = sign_ins.grant(grant(), now).expect("granted");

        assert!(sign_ins.redeem(&code, now).is_some());
        assert!(sign_ins.redeem(&code, now).is_none(), "replayed");
        assert!(sign_ins.redeem(&late, now + CODE_LIFETIME).is_none(), "expired");
    }
}
