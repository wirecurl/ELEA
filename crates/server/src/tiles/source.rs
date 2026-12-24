//! `OpenFreeMap`, which serves vector tiles of the world for free and without a key.

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use elea_map::Tile;
use flate2::read::GzDecoder;
use reqwest::{StatusCode, header, redirect};
use serde::Deserialize;
use tokio::sync::Semaphore;

use super::{Failure, lock};

/// The server, with a description of its current tiles at `planet`.
pub const SERVER: &str = "https://tiles.openfreemap.org/";
/// The fetches at a time, however many browsers ask.
const FETCHES_AT_ONCE: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long what is cached has to do after the server failed.
const PAUSE: Duration = Duration::from_secs(30);
/// Far above the largest tiles, which are some 800 KB packed and 2 MB unpacked.
const MOST_PACKED: usize = 4 << 20;
const MOST_UNPACKED: u64 = 16 << 20;
const MOST_DESCRIPTION: usize = 1 << 20;
const LONGEST_EDITION: usize = 64;
const GZIP: [u8; 2] = [0x1f, 0x8b];

#[derive(Debug)]
pub struct Source {
    client: reqwest::Client,
    server: String,
    fetches: Semaphore,
    failed: Mutex<Option<Instant>>,
}

/// The part of a `TileJSON` that says where the tiles are.
#[derive(Debug, Deserialize)]
struct Description {
    tiles: Vec<String>,
}

impl Source {
    pub fn new(server: String) -> Self {
        let client = reqwest::Client::builder()
            .no_proxy()
            .https_only(server.starts_with("https:"))
            .redirect(redirect::Policy::none())
            .connect_timeout(TIMEOUT)
            .timeout(TIMEOUT)
            // The name of the app and nothing about who runs it.
            .user_agent(format!("{}/{} (self-hosted photo library)", crate::DISPLAY_NAME, env!("CARGO_PKG_VERSION")))
            .build()
            // Fails only when TLS cannot be set up, as without a crypto provider; the server is useless without it.
            .unwrap_or_else(|error| panic!("cannot set up the HTTP client for map tiles: {error}"));
        Self { client, server, fetches: Semaphore::new(FETCHES_AT_ONCE), failed: Mutex::default() }
    }

    /// Whether the server failed a moment ago, so that asking again would only make users wait.
    pub fn is_failing(&self) -> bool {
        lock(&self.failed).is_some_and(|failed| failed.elapsed() < PAUSE)
    }

    /// The name of the current edition. Without one there are no tiles, so any failure counts as one of the server.
    pub async fn edition(&self) -> Result<Arc<str>, Failure> {
        let edition = self.fetch("planet", "application/json", MOST_DESCRIPTION).await.and_then(|bytes| {
            let description = unpack(&bytes).and_then(|bytes| serde_json::from_slice(&bytes).ok());
            description.and_then(|description| self.name(&description)).ok_or(Failure::NoEdition)
        });
        if edition.is_err() {
            *lock(&self.failed) = Some(Instant::now());
        }
        edition
    }

    /// Only the name is taken from the address, so the answer cannot send the server elsewhere.
    fn name(&self, description: &Description) -> Option<Arc<str>> {
        let path = description.tiles.first()?.strip_prefix(&self.server)?;
        let name = path.strip_prefix("planet/")?.strip_suffix("/{z}/{x}/{y}.pbf")?;
        is_edition(name).then(|| name.into())
    }

    /// A vector tile, packed or not. A place without any data has an empty one.
    pub async fn tile(&self, edition: &str, Tile { z, x, y }: Tile) -> Result<Bytes, Failure> {
        let path = format!("planet/{edition}/{z}/{x}/{y}.pbf");
        self.fetch(&path, "application/vnd.mapbox-vector-tile", MOST_PACKED).await
    }

    async fn fetch(&self, path: &str, kind: &str, most: usize) -> Result<Bytes, Failure> {
        // Closed never: the semaphore lives as long as `self`.
        let _permit = self.fetches.acquire().await.map_err(|error| Failure::Io(std::io::Error::other(error)))?;
        let answer = self.ask(path, kind, most).await;
        let is_failure = match &answer {
            Err(Failure::Network(_)) => true,
            Err(Failure::Status(status)) => status.is_server_error() || *status == StatusCode::TOO_MANY_REQUESTS,
            _ => false,
        };
        *lock(&self.failed) = is_failure.then(Instant::now);
        answer
    }

    async fn ask(&self, path: &str, kind: &str, most: usize) -> Result<Bytes, Failure> {
        let request = self.client.get(format!("{}{path}", self.server)).header(header::ACCEPT_ENCODING, "gzip");
        let mut response = request.send().await.map_err(Failure::Network)?;
        if response.status() != StatusCode::OK {
            return Err(Failure::Status(response.status()));
        }
        let is_kind = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.split(';').next() == Some(kind));
        if !is_kind {
            return Err(Failure::NotATile);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(Failure::Network)? {
            if body.len() + chunk.len() > most {
                return Err(Failure::NotATile);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Bytes::from(body))
    }
}

/// Whether this can be the name of an edition, which becomes a part of addresses and of paths.
pub fn is_edition(name: &str) -> bool {
    (1..=LONGEST_EDITION).contains(&name.len())
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The bytes unpacked, unless they are damaged or too many. Blocks.
pub fn unpack(bytes: &[u8]) -> Option<Vec<u8>> {
    // Neither a vector tile nor JSON begins like this.
    if !bytes.starts_with(&GZIP) {
        return Some(bytes.to_vec());
    }
    let mut unpacked = Vec::new();
    let read = GzDecoder::new(bytes).take(MOST_UNPACKED + 1).read_to_end(&mut unpacked);
    (read.is_ok() && u64::try_from(unpacked.len()).is_ok_and(|len| len <= MOST_UNPACKED)).then_some(unpacked)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::{MOST_UNPACKED, is_edition, unpack};

    fn pack(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(bytes).expect("packed");
        encoder.finish().expect("packed")
    }

    #[test]
    fn an_edition_is_a_plain_name() {
        assert!(is_edition("20261220_080001_pt"));
        for name in ["", ".", "..", "a/b", "a b", "ä", &"a".repeat(65)] {
            assert!(!is_edition(name), "{name}");
        }
    }

    #[test]
    fn unpacks_what_is_packed_up_to_a_limit() {
        let most = usize::try_from(MOST_UNPACKED).expect("small");
        let packed = pack(b"tile");

        assert_eq!(unpack(&packed).as_deref(), Some(b"tile".as_slice()));
        assert_eq!(unpack(b"tile").as_deref(), Some(b"tile".as_slice()));
        assert_eq!(unpack(b"").as_deref(), Some(b"".as_slice()));
        assert_eq!(unpack(&packed[..packed.len() - 9]), None);
        assert_eq!(unpack(&pack(&vec![0; most])).map(|bytes| bytes.len()), Some(most));
        assert_eq!(unpack(&pack(&vec![0; most + 1])), None);
    }
}
