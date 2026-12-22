//! The client's address behind reverse proxies: taken from `X-Forwarded-For`, but only from proxies the admin trusts,
//! since anyone can send the header.

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName};
use ipnet::IpNet;

use crate::error::Error;
use crate::state::AppState;

const X_FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");

/// The proxies whose `X-Forwarded-For` the server believes, from `ELEA_TRUSTED_PROXIES`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies(Vec<IpNet>);

impl TrustedProxies {
    /// Parses a comma-separated list of addresses and networks, such as `127.0.0.1, 10.0.0.0/8, fd00::/8`, or returns
    /// the first entry that is neither.
    pub(crate) fn parse(list: &str) -> Result<Self, String> {
        list.split(',')
            .map(str::trim)
            .map(|entry| {
                entry
                    .parse::<IpNet>()
                    .or_else(|_| entry.parse::<IpAddr>().map(IpNet::from))
                    .map_err(|_| entry.to_owned())
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }

    fn trust(&self, ip: IpAddr) -> bool {
        self.0.iter().any(|network| network.contains(&ip))
    }

    /// The address of the client: `peer` unless it is a trusted proxy, else the right-most address in
    /// `X-Forwarded-For` that is not itself trusted, or the left-most when all are. A header with an entry that is not
    /// an address leaves `peer`.
    pub(crate) fn client(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        let peer = peer.to_canonical();
        if !self.trust(peer) {
            return peer;
        }
        let mut client = peer;
        // Each proxy appends the address it saw, so the entries are read from the right, up to the first untrusted one.
        for value in headers.get_all(X_FORWARDED_FOR).iter().rev() {
            let Ok(value) = value.to_str() else { return peer };
            for entry in value.rsplit(',') {
                let Some(hop) = hop(entry.trim()) else { return peer };
                client = hop;
                if !self.trust(hop) {
                    return hop;
                }
            }
        }
        client
    }
}

/// An address in `X-Forwarded-For`, which some proxies write with a port.
fn hop(entry: &str) -> Option<IpAddr> {
    let ip = entry.parse::<IpAddr>().or_else(|_| entry.parse::<SocketAddr>().map(|address| address.ip())).ok()?;
    Some(ip.to_canonical())
}

/// The address of the client a request comes from, through the trusted proxies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAddress(pub IpAddr);

impl FromRequestParts<AppState> for ClientAddress {
    type Rejection = Error;

    fn from_request_parts(parts: &mut Parts, state: &AppState) -> impl Future<Output = Result<Self, Error>> + Send {
        let client = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(peer)| Self(state.config().trusted_proxies.client(peer.ip(), &parts.headers)))
            .ok_or_else(|| Error::internal("the server runs without the peer's address"));
        std::future::ready(client)
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
    use serde_json::json;

    use super::{TrustedProxies, X_FORWARDED_FOR};
    use crate::testing::{PASSWORD, TestApp, TestResponse, request};

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("an address")
    }

    fn proxies(list: &str) -> TrustedProxies {
        TrustedProxies::parse(list).expect("a valid list")
    }

    fn forwarded(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(X_FORWARDED_FOR, HeaderValue::from_str(value).expect("a header value"));
        }
        headers
    }

    #[test]
    fn parses_addresses_and_networks() {
        let parsed = proxies(" 127.0.0.1 ,10.0.0.0/8, ::1, fd7a:115c:a1e0::/48");

        for trusted in ["127.0.0.1", "10.200.3.4", "::1", "fd7a:115c:a1e0:ab12::1"] {
            assert!(parsed.trust(ip(trusted)), "{trusted}");
        }
        for untrusted in ["127.0.0.2", "11.0.0.1", "::2", "fd7a:115c:a1e1::1"] {
            assert!(!parsed.trust(ip(untrusted)), "{untrusted}");
        }
    }

    #[test]
    fn refuses_entries_that_are_not_addresses_or_networks() {
        for (list, entry) in [
            ("localhost", "localhost"),
            ("10.0.0.1, 10.0.0.0/33", "10.0.0.0/33"),
            ("10.0.0.1,", ""),
            ("::1/129", "::1/129"),
            ("10.0.0.1:80", "10.0.0.1:80"),
            ("10.0.0.0/8/8", "10.0.0.0/8/8"),
            (" ", ""),
        ] {
            assert_eq!(TrustedProxies::parse(list), Err(entry.to_owned()), "{list:?}");
        }
    }

    #[test]
    fn ignores_the_header_from_a_peer_that_is_not_trusted() {
        let headers = forwarded(&["203.0.113.7"]);

        assert_eq!(TrustedProxies::default().client(ip("192.0.2.1"), &headers), ip("192.0.2.1"));
        assert_eq!(proxies("10.0.0.0/8").client(ip("192.0.2.1"), &headers), ip("192.0.2.1"));
    }

    #[test]
    fn takes_the_address_a_trusted_proxy_forwards() {
        let proxies = proxies("127.0.0.1");

        assert_eq!(proxies.client(ip("127.0.0.1"), &forwarded(&["203.0.113.7"])), ip("203.0.113.7"));
        assert_eq!(proxies.client(ip("127.0.0.1"), &HeaderMap::new()), ip("127.0.0.1"), "no header: the peer");
    }

    #[test]
    fn takes_the_right_most_address_that_is_not_trusted() {
        let proxies = proxies("127.0.0.1, 10.0.0.0/8");
        let client = |values: &[&str]| proxies.client(ip("127.0.0.1"), &forwarded(values));

        assert_eq!(client(&["198.51.100.1, 203.0.113.7, 10.0.0.5"]), ip("203.0.113.7"), "the left one is made up");
        assert_eq!(client(&["198.51.100.1, 203.0.113.7", "10.0.0.5, 10.1.0.9"]), ip("203.0.113.7"), "several lines");
        assert_eq!(client(&["10.0.0.7,10.0.0.5"]), ip("10.0.0.7"), "all trusted: the left-most");
        assert_eq!(client(&["203.0.113.7:51234", "[2001:db8::7]:443"]), ip("2001:db8::7"), "with ports");
    }

    #[test]
    fn a_malformed_header_leaves_the_peer() {
        let proxies = proxies("127.0.0.1, 10.0.0.0/8");
        let client = |values: &[&str]| proxies.client(ip("127.0.0.1"), &forwarded(values));

        for values in [&["unknown"][..], &["203.0.113.7, , 10.0.0.5"], &[""], &["203.0.113.7 10.0.0.5"], &["_hidden"]] {
            assert_eq!(client(values), ip("127.0.0.1"), "{values:?}");
        }
        assert_eq!(client(&["garbage, 203.0.113.7"]), ip("203.0.113.7"), "what lies beyond the client is not read");
        let mut headers = HeaderMap::new();
        headers.insert(X_FORWARDED_FOR, HeaderValue::from_bytes(b"203.0.113.\xff").expect("a header value"));
        assert_eq!(proxies.client(ip("127.0.0.1"), &headers), ip("127.0.0.1"), "not text");
    }

    #[test]
    fn handles_ipv6_and_mapped_ipv4() {
        let proxies = proxies("::1, 10.0.0.0/8");

        assert_eq!(proxies.client(ip("::1"), &forwarded(&["2001:db8:1:2::7"])), ip("2001:db8:1:2::7"));
        assert_eq!(proxies.client(ip("::ffff:10.0.0.1"), &forwarded(&["::ffff:203.0.113.7"])), ip("203.0.113.7"));
        assert_eq!(proxies.client(ip("::ffff:192.0.2.1"), &forwarded(&["203.0.113.7"])), ip("192.0.2.1"));
    }

    /// A server behind a proxy on the same host; test requests come from 127.0.0.1.
    fn behind_a_proxy() -> TestApp {
        TestApp::with(|config| config.trusted_proxies = proxies("127.0.0.1"))
    }

    async fn sign_in(app: &TestApp, username: &str, password: &str, client: &str) -> TestResponse {
        let body = json!({ "username": username, "password": password });
        app.send(request(Method::POST, "/api/auth/session").header(X_FORWARDED_FOR, client).json(&body)).await
    }

    async fn guess_too_often(app: &TestApp, client: impl Fn(u16) -> String) {
        for n in 0..21 {
            sign_in(app, &format!("user{n}"), "wrong password", &client(n)).await;
        }
    }

    fn assert_blocked(response: &TestResponse) {
        assert_eq!(
            (response.status, response.error()),
            (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts".to_owned())
        );
    }

    #[tokio::test]
    async fn the_sign_in_throttle_counts_per_forwarded_client() {
        let app = behind_a_proxy();
        app.sign_up("anna", false).await;
        guess_too_often(&app, |_| "203.0.113.7".to_owned()).await;

        assert_blocked(&sign_in(&app, "anna", PASSWORD, "203.0.113.7").await);
        assert_eq!(sign_in(&app, "anna", PASSWORD, "198.51.100.9").await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn without_trusted_proxies_the_header_changes_nothing() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        guess_too_often(&app, |n| format!("203.0.113.{n}")).await;

        assert_blocked(&sign_in(&app, "anna", PASSWORD, "198.51.100.9").await);
    }

    #[tokio::test]
    async fn forwarded_ipv6_clients_count_per_network() {
        let app = behind_a_proxy();
        app.sign_up("anna", false).await;
        guess_too_often(&app, |n| format!("2001:db8:1:2::{n:x}")).await;

        assert_blocked(&sign_in(&app, "anna", PASSWORD, "2001:db8:1:2:ffff::1").await);
        assert_eq!(sign_in(&app, "anna", PASSWORD, "2001:db8:1:3::1").await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn link_tokens_that_open_nothing_count_per_forwarded_client() {
        let app = behind_a_proxy();
        let guess = |client: &str| {
            let token = crate::auth::token::Token::generate().expect("a token");
            let uri = format!("/api/public/links/{}", token.as_str());
            app.send(request(Method::GET, &uri).header(X_FORWARDED_FOR, format!("{client}, 127.0.0.1")).empty())
        };
        for _ in 0..=20 {
            assert_eq!(guess("203.0.113.7").await.status, StatusCode::NOT_FOUND);
        }

        assert_blocked(&guess("203.0.113.7").await);
        assert_eq!(guess("198.51.100.9").await.status, StatusCode::NOT_FOUND, "another visitor");
    }
}
