//! Serves the system's media player and the map, which cannot send the API key or device token: a server on the
//! loopback interface adds it. Videos are forwarded with byte ranges, so the player can seek; tiles of the map are kept.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use hyper::body::Incoming;
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tokio::time::Instant;
use uuid::Uuid;

use crate::backend::Backend;
use crate::elea::{Sight, VideoRequest};
use crate::error::Result;
use crate::map::{self, Style, Tile};
use crate::{Inner, VideoExtent, elea, lock};

/// The headers a player needs to know what it gets and to seek.
const FORWARDED: [header::HeaderName; 4] =
    [header::CONTENT_TYPE, header::CONTENT_LENGTH, header::CONTENT_RANGE, header::ACCEPT_RANGES];

/// How long a player is kept waiting at most while an Elea server makes a transcode.
const TRANSCODE_WAIT: Duration = Duration::from_secs(600);

const TILES: &str = "tiles";
const VIDEOS: &str = "videos";

/// How many of the latest videos keep their address: far more than play or wait for their turn at a time.
const MAX_VIDEOS: usize = 1024;

/// A video as a player was given it.
#[derive(Debug, Clone)]
pub(crate) struct Video {
    pub asset: String,
    pub sight: Sight,
    /// The original is asked for, although a light version may stand in for it.
    pub original: bool,
    pub extent: VideoExtent,
}

/// The file a player got first. All its later requests are for this one, or it would mix the bytes of two.
#[derive(Debug, Clone)]
struct Playing {
    light: bool,
    etag: Option<String>,
}

/// The videos players were given an address of, by its number.
#[derive(Debug, Default)]
struct Videos {
    first: usize,
    latest: VecDeque<(Video, Option<Playing>)>,
}

impl Videos {
    fn add(&mut self, video: Video) -> usize {
        if self.latest.len() == MAX_VIDEOS {
            self.latest.pop_front();
            self.first += 1;
        }
        self.latest.push_back((video, None));
        self.first + self.latest.len() - 1
    }

    fn get(&self, number: usize) -> Option<(Video, Option<Playing>)> {
        self.latest.get(number.checked_sub(self.first)?).cloned()
    }

    fn keep(&mut self, number: usize, playing: Playing) {
        let entry = number.checked_sub(self.first).and_then(|index| self.latest.get_mut(index));
        if let Some((_, kept)) = entry {
            *kept = Some(playing);
        }
    }
}

#[derive(Debug)]
pub(crate) struct Proxy {
    address: SocketAddr,
    /// Keeps other programs on this computer from reading the library through the server.
    token: String,
    videos: Arc<Mutex<Videos>>,
}

impl Proxy {
    /// Listens on a free port of the loopback interface until the runtime shuts down.
    pub async fn start(library: Weak<Inner>) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = listener.local_addr()?;
        let token = Arc::<str>::from(random_token()?);
        let videos = Arc::<Mutex<Videos>>::default();
        let server = Self { address, token: token.to_string(), videos: Arc::clone(&videos) };
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    // Out of file descriptors, most likely; give the open connections time to end.
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                };
                let library = library.clone();
                let token = token.clone();
                let videos = Arc::clone(&videos);
                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let library = library.clone();
                        let token = token.clone();
                        let videos = Arc::clone(&videos);
                        async move { Ok::<_, Infallible>(answer(request, &token, &library, &videos).await) }
                    });
                    // A player that stops reading ends the connection; nothing to report.
                    let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), service).await;
                });
            }
        });
        Ok(server)
    }

    /// Where a player finds the video, each player at an address of its own.
    pub fn video_url(&self, video: Video) -> String {
        format!("http://{}/{}/{VIDEOS}/{}", self.address, self.token, lock(&self.videos).add(video))
    }

    /// The video at `url` if a player got its light version there.
    pub fn light_video(&self, url: &str) -> Option<Video> {
        let number = url.rsplit_once('/')?.1.parse().ok()?;
        let (video, playing) = lock(&self.videos).get(number)?;
        playing.is_some_and(|playing| playing.light).then_some(video)
    }

    /// Where the map finds its tiles, up to `{z}/{x}/{y}.png`.
    pub fn tiles_url(&self, style: Style) -> String {
        format!("http://{}/{}/{TILES}/{}/", self.address, self.token, style.name())
    }
}

async fn answer(
    request: Request<Incoming>,
    token: &str,
    library: &Weak<Inner>,
    videos: &Mutex<Videos>,
) -> Response<reqwest::Body> {
    if request.method() != Method::GET {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    let parts: Vec<&str> = request.uri().path().trim_start_matches('/').split('/').collect();
    let Some(library) = library.upgrade() else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    match parts[..] {
        [given, VIDEOS, number] if given == token => match number.parse() {
            Ok(number) => play(library, videos, number, request.headers()).await,
            Err(_) => status(StatusCode::NOT_FOUND),
        },
        [given, TILES, style, z, x, y] if given == token => match Tile::parse(style, z, x, y) {
            Some(tile) => match map::tile(&library, tile).await {
                Some(tile) => png(tile),
                None => status(StatusCode::BAD_GATEWAY),
            },
            None => status(StatusCode::NOT_FOUND),
        },
        _ => status(StatusCode::NOT_FOUND),
    }
}

fn png(bytes: Vec<u8>) -> Response<reqwest::Body> {
    let mut response = Response::new(reqwest::Body::from(bytes));
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    response
}

async fn play(
    library: Arc<Inner>,
    videos: &Mutex<Videos>,
    number: usize,
    headers: &HeaderMap,
) -> Response<reqwest::Body> {
    let Some((video, playing)) = lock(videos).get(number) else {
        return status(StatusCode::NOT_FOUND);
    };
    let range = headers.get(header::RANGE).and_then(|value| value.to_str().ok());
    let backend = library.live_session().map(|session| session.backend);
    let codecs = lock(&library.codecs).clone();
    // The library may close while a video plays.
    drop(library);
    let client = match backend {
        Some(Backend::Immich(client)) => client,
        Some(Backend::Elea(client)) => {
            let Ok(asset) = Uuid::parse_str(&video.asset) else {
                return status(StatusCode::NOT_FOUND);
            };
            let Video { sight, original, extent, .. } = &video;
            let (sight, original) = (*sight, *original);
            let source = Source { client: &client, asset, sight, original, extent, codecs: &codecs, range };
            if let Some(playing) = playing {
                return source.go_on(&playing).await;
            }
            let (response, playing) = source.start().await;
            if let Some(playing) = playing {
                lock(videos).keep(number, playing);
            }
            return response;
        }
        None => return status(StatusCode::SERVICE_UNAVAILABLE),
    };
    match client.video(&video.asset, range).await {
        Ok(download) => forward(download.into_response()),
        Err(elea_immich::Error::Server { status: code, .. }) => status(
            StatusCode::from_u16(code).ok().filter(StatusCode::is_client_error).unwrap_or(StatusCode::BAD_GATEWAY),
        ),
        Err(elea_immich::Error::NotFound) => status(StatusCode::NOT_FOUND),
        Err(_) => status(StatusCode::BAD_GATEWAY),
    }
}

/// The videos of an Elea server for a player that decodes `codecs`, as the API names them.
struct Source<'a> {
    client: &'a elea::Client,
    asset: Uuid,
    sight: Sight,
    original: bool,
    extent: &'a VideoExtent,
    codecs: &'a str,
    range: Option<&'a str>,
}

impl Source<'_> {
    /// The light version, or while there is none the original if the player decodes it. Waits while the server makes the
    /// one that is needed.
    async fn start(&self) -> (Response<reqwest::Body>, Option<Playing>) {
        // It is H.264, which not every build of FFmpeg decodes.
        let wants_light = !self.original && self.codecs.split(',').any(|codec| codec == "h264");
        let started = Instant::now();
        loop {
            if wants_light {
                match self.ask(true, None).await {
                    Ok(response) if response.status() != StatusCode::ACCEPTED => return got(response, true),
                    // It is being made or cannot be, or the server knows of none yet.
                    Ok(_) | Err(elea::Error::Api { .. }) => {}
                    Err(error) => return (failed(&error), None),
                }
            }
            match self.ask(false, None).await {
                Ok(response) if response.status() == StatusCode::ACCEPTED => {
                    let wait = retry_after(response.headers());
                    if started.elapsed() + wait > TRANSCODE_WAIT {
                        return (status(StatusCode::GATEWAY_TIMEOUT), None);
                    }
                    tokio::time::sleep(wait).await;
                }
                Ok(response) => return got(response, false),
                Err(error) => return (failed(&error), None),
            }
        }
    }

    /// More of the file the player has begun with.
    async fn go_on(&self, playing: &Playing) -> Response<reqwest::Body> {
        match self.ask(playing.light, playing.etag.as_deref()).await {
            Ok(response) if response.status() == StatusCode::ACCEPTED => status(StatusCode::GONE),
            Ok(response) => forward(response.into()),
            Err(error) => failed(&error),
        }
    }

    async fn ask(&self, light: bool, etag: Option<&str>) -> std::result::Result<reqwest::Response, elea::Error> {
        let request = VideoRequest { light, extent: self.extent.query(), range: self.range, etag };
        self.client.video(self.asset, self.sight, self.codecs, request).await
    }
}

/// The file a player begins with.
fn got(response: reqwest::Response, light: bool) -> (Response<reqwest::Body>, Option<Playing>) {
    let etag = response.headers().get(header::ETAG).and_then(|value| value.to_str().ok()).map(str::to_owned);
    (forward(response.into()), Some(Playing { light, etag }))
}

fn failed(error: &elea::Error) -> Response<reqwest::Body> {
    let code = match error {
        elea::Error::Api { status, .. } => StatusCode::from_u16(*status).ok().filter(StatusCode::is_client_error),
        _ => None,
    };
    status(code.unwrap_or(StatusCode::BAD_GATEWAY))
}

/// The wait a `202 Accepted` asks for, held to between one and thirty seconds.
fn retry_after(headers: &HeaderMap) -> Duration {
    let seconds = headers
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(5);
    Duration::from_secs(seconds.clamp(1, 30))
}

/// The answer of the server as the player gets it.
fn forward(upstream: hyper::Response<reqwest::Body>) -> Response<reqwest::Body> {
    let (upstream, body) = upstream.into_parts();
    let mut response = Response::new(body);
    *response.status_mut() = upstream.status;
    copy_headers(&upstream.headers, response.headers_mut());
    response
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

#[cfg(test)]
mod tests {
    use super::{MAX_VIDEOS, Playing, Video, Videos};
    use crate::VideoExtent;
    use crate::elea::Sight;

    #[test]
    fn remembers_the_latest_videos() {
        let mut videos = Videos::default();
        let extent = VideoExtent::default();
        let video = Video { asset: "a".to_owned(), sight: Sight::Library, original: false, extent };
        let numbers: Vec<_> = (0..=MAX_VIDEOS).map(|_| videos.add(video.clone())).collect();
        assert_eq!(numbers, (0..=MAX_VIDEOS).collect::<Vec<_>>());
        for number in [0, 1, MAX_VIDEOS] {
            videos.keep(number, Playing { light: true, etag: None });
        }
        assert!(videos.get(0).is_none(), "the oldest made room");
        for (number, plays) in [(1, true), (2, false), (MAX_VIDEOS, true)] {
            assert_eq!(videos.get(number).expect("remembered").1.is_some(), plays, "{number}");
        }
        assert!(videos.get(MAX_VIDEOS + 1).is_none());
    }
}
