//! Signing in through the system browser (RFC 8252). A listener on a random port of 127.0.0.1 waits for the browser to
//! bring the server's answer. The answer counts only with the `state` this install made, and its code is worth nothing
//! without the PKCE verifier (RFC 7636), which never leaves the app.

use std::convert::Infallible;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64ct::{Base64UrlUnpadded, Encoding};
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use reqwest::Url;
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::sync::{Notify, oneshot};
use tokio::task::JoinSet;

use crate::error::{Error, Result};

/// How long the user has in the browser; the server forgets the sign-in after as long.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10 * 60);
const CALLBACK_PATH: &str = "/callback";
/// Browsers open connections ahead of time and may leave them idle.
const IDLE_CONNECTION: Duration = Duration::from_secs(30);

/// The sentences the browser shows on the page it lands on: `done` once the answer reached the app, `refused` for a
/// request the app does not wait for. In the app's language.
#[derive(Debug, Clone)]
pub struct BrowserPages {
    pub done: String,
    pub refused: String,
}

/// 32 random bytes in unpadded base64url: a verifier or a `state`.
pub(crate) fn secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(Base64UrlUnpadded::encode_string(&bytes))
}

/// The PKCE challenge (S256) of `verifier`.
pub(crate) fn challenge(verifier: &str) -> String {
    Base64UrlUnpadded::encode_string(&Sha256::digest(verifier.as_bytes()))
}

/// What the browser brought.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    Code(String),
    /// The person cancelled, or the server refused the sign-in.
    Refused,
}

/// The listener the browser brings the answer to.
pub(crate) struct Loopback {
    listener: TcpListener,
    redirect_uri: String,
}

impl Loopback {
    /// Listens on a free port of 127.0.0.1, which only this computer reaches.
    pub async fn bind() -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let redirect_uri = format!("http://{}{CALLBACK_PATH}", listener.local_addr()?);
        Ok(Self { listener, redirect_uri })
    }

    /// Where the server sends the browser with its answer.
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Answers the browser until a request to the callback carries `state`, then returns its code and closes the port.
    /// Other requests are refused and the wait goes on. Ends early when `cancel` is notified or `timeout` passes, and
    /// closes every connection then.
    pub async fn wait(self, state: &str, pages: &BrowserPages, timeout: Duration, cancel: &Notify) -> Result<String> {
        let (sender, mut answered) = oneshot::channel();
        let waiting = Arc::new(Waiting {
            state: state.to_owned(),
            done: page(&pages.done),
            refused: page(&pages.refused),
            sender: Mutex::new(Some(sender)),
        });
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        // Closes the connections when dropped.
        let mut connections = JoinSet::new();
        let answer = loop {
            tokio::select! {
                accepted = self.listener.accept() => {
                    let Ok((stream, _)) = accepted else { continue };
                    let waiting = Arc::clone(&waiting);
                    connections.spawn(async move {
                        let service = service_fn(move |request| {
                            let waiting = Arc::clone(&waiting);
                            async move { Ok::<_, Infallible>(waiting.answer(&request)) }
                        });
                        // One request per connection, so nothing is served once the wait is over.
                        let connection = http1::Builder::new()
                            .keep_alive(false)
                            .timer(TokioTimer::new())
                            .header_read_timeout(IDLE_CONNECTION)
                            .serve_connection(TokioIo::new(stream), service);
                        // A browser that goes away early ends the connection; nothing to report.
                        let _ = connection.await;
                    });
                }
                Some(_) = connections.join_next() => {}
                Ok(answer) = &mut answered => break answer,
                () = cancel.notified() => return Err(Error::SignInCancelled),
                () = &mut deadline => return Err(Error::SignInTimedOut),
            }
        };
        // The browser is still to get the page that says so.
        connections.detach_all();
        match answer {
            Answer::Code(code) => Ok(code),
            Answer::Refused => Err(Error::SignInCancelled),
        }
    }
}

/// What the connections share while the app waits.
struct Waiting {
    state: String,
    done: String,
    refused: String,
    sender: Mutex<Option<oneshot::Sender<Answer>>>,
}

impl Waiting {
    fn answer(&self, request: &Request<Incoming>) -> Response<String> {
        match self.read(request) {
            Some(answer) => {
                let sender = self.sender.lock().unwrap_or_else(PoisonError::into_inner).take();
                match sender.map(|sender| sender.send(answer)) {
                    Some(Ok(())) => html(StatusCode::OK, self.done.clone()),
                    // Answered already on another connection.
                    _ => html(StatusCode::NOT_FOUND, self.refused.clone()),
                }
            }
            None => html(StatusCode::NOT_FOUND, self.refused.clone()),
        }
    }

    /// The answer a request brings, if it is the one the app waits for.
    fn read(&self, request: &Request<Incoming>) -> Option<Answer> {
        if request.method() != Method::GET || request.uri().path() != CALLBACK_PATH {
            return None;
        }
        let url = Url::parse(&format!("http://127.0.0.1{}", request.uri())).ok()?;
        let parameter =
            |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
        if parameter("state").as_deref() != Some(self.state.as_str()) {
            return None;
        }
        match (parameter("code"), parameter("error")) {
            (Some(code), None) if !code.is_empty() => Some(Answer::Code(code)),
            (None, Some(_)) => Some(Answer::Refused),
            _ => None,
        }
    }
}

fn html(status: StatusCode, body: String) -> Response<String> {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
    );
    response
}

/// A page that shows `text`, in the browser's light or dark scheme.
fn page(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
         <title>{text}</title><style>:root{{color-scheme:light dark}}body{{font:1.1rem system-ui,sans-serif;\
         display:grid;place-items:center;min-height:90vh;margin:0 1rem;text-align:center}}</style></head>\
         <body><p>{text}</p></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::sync::Notify;

    use super::{BrowserPages, IDLE_CONNECTION, Loopback, challenge, secret};
    use crate::error::Error;

    fn pages() -> BrowserPages {
        BrowserPages { done: "You can close this tab.".to_owned(), refused: "Not <this> one.".to_owned() }
    }

    /// Starts waiting for `state` and returns where to send the browser and the wait itself.
    async fn waiting(state: &str, timeout: Duration) -> (String, tokio::task::JoinHandle<Result<String, Error>>) {
        let loopback = Loopback::bind().await.expect("a free port");
        let redirect = loopback.redirect_uri().to_owned();
        let state = state.to_owned();
        let wait = tokio::spawn(async move { loopback.wait(&state, &pages(), timeout, &Notify::new()).await });
        (redirect, wait)
    }

    async fn get(url: &str) -> (u16, String) {
        let response = reqwest::get(url).await.expect("an answer");
        (response.status().as_u16(), response.text().await.expect("a page"))
    }

    #[test]
    fn the_challenge_is_the_s256_of_the_verifier() {
        // The example of RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let (first, second) = (secret().expect("random"), secret().expect("random"));
        assert_ne!(first, second);
        assert_eq!(first.len(), 43, "within the 43 to 128 characters of a verifier");
        assert!(first.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'));
    }

    #[tokio::test]
    async fn listens_on_loopback_only() {
        let loopback = Loopback::bind().await.expect("a free port");
        let uri = reqwest::Url::parse(loopback.redirect_uri()).expect("a URL");

        assert_eq!(uri.host_str(), Some("127.0.0.1"));
        assert!(uri.port().is_some_and(|port| port != 0));
        assert_eq!(uri.path(), "/callback");
        assert!(loopback.listener.local_addr().expect("address").ip().is_loopback());
    }

    #[tokio::test]
    async fn takes_the_code_that_comes_with_its_state() {
        let (redirect, wait) = waiting("the-state", Duration::from_secs(10)).await;

        let (status, page) = get(&format!("{redirect}?code=the-code&state=the-state")).await;

        assert_eq!(status, 200);
        assert!(page.contains("<p>You can close this tab.</p>"), "{page}");
        assert_eq!(wait.await.expect("joined").expect("a code"), "the-code");
    }

    #[tokio::test]
    async fn refuses_another_state_and_keeps_waiting() {
        let (redirect, wait) = waiting("the-state", Duration::from_secs(10)).await;

        for wrong in ["state=other&code=stolen", "code=stolen", "state=the-state", "state=the-state&code="] {
            let (status, page) = get(&format!("{redirect}?{wrong}")).await;
            assert_eq!(status, 404, "{wrong}");
            assert!(page.contains("Not &lt;this&gt; one."), "{page}");
        }
        assert!(!wait.is_finished());
        get(&format!("{redirect}?state=the-state&code=right")).await;

        assert_eq!(wait.await.expect("joined").expect("a code"), "right");
    }

    #[tokio::test]
    async fn other_paths_do_not_end_the_wait_and_the_port_closes_after_the_answer() {
        let (redirect, wait) = waiting("s", Duration::from_secs(10)).await;
        let origin = redirect.trim_end_matches("/callback").to_owned();

        assert_eq!(get(&format!("{origin}/favicon.ico")).await.0, 404);
        assert_eq!(get(&format!("{origin}/callback/more?state=s&code=c")).await.0, 404);
        let post = reqwest::Client::new().post(format!("{redirect}?state=s&code=c")).send().await.expect("answer");
        assert_eq!(post.status().as_u16(), 404);
        assert_eq!(get(&format!("{redirect}?state=s&code=c")).await.0, 200);
        assert_eq!(wait.await.expect("joined").expect("a code"), "c");

        let again = reqwest::get(format!("{redirect}?state=s&code=c")).await;
        assert!(again.is_err(), "nothing listens any more");
    }

    #[tokio::test]
    async fn an_error_from_the_server_ends_the_sign_in() {
        let (redirect, wait) = waiting("s", Duration::from_secs(10)).await;

        assert_eq!(get(&format!("{redirect}?error=access_denied&state=s")).await.0, 200);

        assert!(matches!(wait.await.expect("joined"), Err(Error::SignInCancelled)));
    }

    #[tokio::test]
    async fn gives_up_after_the_timeout() {
        let (_, wait) = waiting("s", Duration::from_millis(50)).await;

        assert!(matches!(wait.await.expect("joined"), Err(Error::SignInTimedOut)));
    }

    #[tokio::test]
    async fn the_app_can_cancel_the_wait() {
        let loopback = Loopback::bind().await.expect("a free port");
        let cancel = Notify::new();
        cancel.notify_one();

        let result = loopback.wait("s", &pages(), Duration::from_secs(10), &cancel).await;

        assert!(matches!(result, Err(Error::SignInCancelled)));
    }

    #[tokio::test]
    async fn cancelling_closes_the_connections_that_are_open() {
        let loopback = Loopback::bind().await.expect("a free port");
        let address = loopback.listener.local_addr().expect("address");
        let cancel = Arc::new(Notify::new());
        let cancelled = Arc::clone(&cancel);
        let wait =
            tokio::spawn(async move { loopback.wait("s", &pages(), Duration::from_secs(600), &cancelled).await });
        // One as browsers open ahead of a request, and one in the middle of its request.
        let mut idle = TcpStream::connect(address).await.expect("connect");
        let mut busy = TcpStream::connect(address).await.expect("connect");
        busy.write_all(b"GET /callback").await.expect("write");
        // Answered once the two before it were accepted.
        assert_eq!(get(&format!("http://{address}/")).await.0, 404);

        cancel.notify_one();

        assert!(matches!(wait.await.expect("joined"), Err(Error::SignInCancelled)));
        for connection in [&mut idle, &mut busy] {
            let closed = tokio::time::timeout(IDLE_CONNECTION / 3, connection.read(&mut [0; 1])).await;
            assert!(matches!(closed.expect("closed at once"), Ok(0) | Err(_)));
        }
    }
}
