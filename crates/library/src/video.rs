//! Streams videos to the system's media player, which cannot send the API key: a server on the
//! loopback interface adds the key and forwards byte ranges, so the player can seek.

use std::convert::Infallible;
use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use elea_immich::Client;
use hyper::body::Incoming;
use hyper::header::{self, HeaderMap};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;

use crate::error::Result;

/// The headers a player needs to know what it gets and to seek.
const FORWARDED: [header::HeaderName; 4] =
    [header::CONTENT_TYPE, header::CONTENT_LENGTH, header::CONTENT_RANGE, header::ACCEPT_RANGES];

/// The client of the signed-in account, if any.
pub(crate) type Clients = Arc<dyn Fn() -> Option<Client> + Send + Sync>;

#[derive(Debug)]
pub(crate) struct VideoServer {
    address: SocketAddr,
    /// Keeps other programs on this computer from reading the library through the server.
    token: String,
}

impl VideoServer {
    /// Listens on a free port of the loopback interface until the runtime shuts down.
    pub async fn start(clients: Clients) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = listener.local_addr()?;
        let token = Arc::<str>::from(random_token()?);
        let server = Self { address, token: token.to_string() };
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    // Out of file descriptors, most likely; give the open connections time to end.
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                };
                let clients = clients.clone();
                let token = token.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let clients = clients.clone();
                        let token = token.clone();
                        async move { Ok::<_, Infallible>(answer(request, &token, &clients).await) }
                    });
                    // A player that stops reading ends the connection; nothing to report.
                    let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), service).await;
                });
            }
        });
        Ok(server)
    }

    /// Where the player finds the video of the asset.
    pub fn url(&self, asset_id: &str) -> String {
        format!("http://{}/{}/{asset_id}", self.address, self.token)
    }
}

async fn answer(request: Request<Incoming>, token: &str, clients: &Clients) -> Response<reqwest::Body> {
    if request.method() != Method::GET {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    let mut parts = request.uri().path().trim_start_matches('/').split('/');
    let (Some(given), Some(id), None) = (parts.next(), parts.next(), parts.next()) else {
        return status(StatusCode::NOT_FOUND);
    };
    if given != token || !elea_immich::is_id(id) {
        return status(StatusCode::NOT_FOUND);
    }
    let Some(client) = clients() else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    let range = request.headers().get(header::RANGE).and_then(|value| value.to_str().ok());
    match client.video(id, range).await {
        Ok(download) => {
            let (upstream, body) = download.into_response().into_parts();
            let mut response = Response::new(body);
            *response.status_mut() = upstream.status;
            copy_headers(&upstream.headers, response.headers_mut());
            response
        }
        Err(elea_immich::Error::Server { status: code, .. }) => status(
            StatusCode::from_u16(code).ok().filter(StatusCode::is_client_error).unwrap_or(StatusCode::BAD_GATEWAY),
        ),
        Err(elea_immich::Error::NotFound) => status(StatusCode::NOT_FOUND),
        Err(_) => status(StatusCode::BAD_GATEWAY),
    }
}

fn copy_headers(from: &HeaderMap, to: &mut HeaderMap) {
    for name in FORWARDED {
        if let Some(value) = from.get(&name) {
            to.insert(name, value.clone());
        }
    }
}

fn status(code: StatusCode) -> Response<reqwest::Body> {
    let mut response = Response::new(reqwest::Body::from(""));
    *response.status_mut() = code;
    response
}

fn random_token() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(bytes.iter().fold(String::with_capacity(32), |mut token, byte| {
        let _ = write!(token, "{byte:02x}");
        token
    }))
}
