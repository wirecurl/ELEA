use std::net::SocketAddr;
use std::time::Duration;

use jiff::civil::Date;
use reqwest::{Method, RequestBuilder, Response, StatusCode, redirect};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use url::{Host, Url};

use crate::model::{
    Access, Album, AlbumDto, ApiKey, AssetChanges, AssetDetails, AssetDto, AssetPage, AssetStatistics, BucketColumns,
    BucketDto, BucketFilter, MediaSize, Memory, MemoryDto, PeoplePageDto, Person, SearchDto, ServerFeatures,
    ServerVersion, TimeBucket, TimelineAsset, User,
};
use crate::{AddressProblem, Error};

/// The oldest server version the client has been verified against.
pub const MINIMUM_VERSION: ServerVersion = ServerVersion { major: 3, minor: 0, patch: 0 };

const PEOPLE_PAGE_SIZE: u32 = 500;
const SEARCH_PAGE_SIZE: u32 = 250;
/// The most the metadata search returns at once.
const ASSET_PAGE_SIZE: u32 = 1000;

/// A connection to one Immich server with one API key.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    base: Url,
    key: ApiKey,
    access: Access,
}

impl Client {
    /// `base` comes from [`crate::parse_server_address`].
    pub fn new(base: Url, key: ApiKey, access: Access) -> Result<Self, Error> {
        Self::build(base, key, access, reqwest::Client::builder())
    }

    /// Like [`Client::new`], but connects only to `addresses`, which the caller resolved the host to and checked; a
    /// later DNS answer cannot point the client elsewhere. No proxy is used, since it would resolve the host itself.
    pub fn pinned(base: Url, key: ApiKey, access: Access, addresses: &[SocketAddr]) -> Result<Self, Error> {
        let mut builder = reqwest::Client::builder().no_proxy();
        if let Some(Host::Domain(domain)) = base.host() {
            builder = builder.resolve_to_addrs(domain, addresses);
        }
        Self::build(base, key, access, builder)
    }

    fn build(base: Url, key: ApiKey, access: Access, builder: reqwest::ClientBuilder) -> Result<Self, Error> {
        let origin = base.origin();
        // The API key travels in a header, so a redirect to another origin must not be followed.
        let redirects = redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5 || attempt.url().origin() != origin {
                attempt.stop()
            } else {
                attempt.follow()
            }
        });
        let http = builder
            .user_agent(concat!("elea/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(60))
            .redirect(redirects)
            .build()
            .map_err(Error::Network)?;
        Ok(Self { http, base, key, access })
    }

    #[must_use]
    pub fn access(&self) -> Access {
        self.access
    }

    #[must_use]
    pub fn base(&self) -> &Url {
        &self.base
    }

    /// The server's version, refused when it is older than [`MINIMUM_VERSION`].
    pub async fn version(&self) -> Result<ServerVersion, Error> {
        let version: ServerVersion = self.get_json("server/version", &[]).await?;
        if version < MINIMUM_VERSION {
            return Err(Error::UnsupportedVersion {
                found: version.to_string(),
                required: MINIMUM_VERSION.to_string(),
            });
        }
        Ok(version)
    }

    pub async fn features(&self) -> Result<ServerFeatures, Error> {
        self.get_json("server/features", &[]).await
    }

    pub async fn current_user(&self) -> Result<User, Error> {
        self.get_json("users/me", &[]).await
    }

    /// The months that hold assets matching `filter`, newest first.
    pub async fn time_buckets(&self, filter: &BucketFilter) -> Result<Vec<TimeBucket>, Error> {
        let buckets: Vec<BucketDto> = self.get_json("timeline/buckets", &filter.query()).await?;
        buckets.into_iter().map(TimeBucket::try_from).collect()
    }

    /// The assets of one month matching `filter`, newest first.
    pub async fn time_bucket(&self, filter: &BucketFilter, month: Date) -> Result<Vec<TimelineAsset>, Error> {
        let mut query = filter.query();
        query.push(("timeBucket", month.to_string()));
        let columns: BucketColumns = self.get_json("timeline/bucket", &query).await?;
        columns.into_assets()
    }

    /// How many of the account's assets are on its timeline or in its archive: those not in the trash, not locked
    /// and not hidden like the videos of Live Photos.
    pub async fn visible_asset_count(&self) -> Result<u64, Error> {
        let mut total = 0;
        for visibility in ["timeline", "archive"] {
            let stats: AssetStatistics =
                self.get_json("assets/statistics", &[("visibility", visibility.to_owned())]).await?;
            total += stats.total;
        }
        Ok(total)
    }

    /// One page of the account's assets that are not in the trash, oldest first, counting from 1. Hidden assets,
    /// such as the videos of Live Photos, are included.
    pub async fn assets_page(&self, page: u32) -> Result<AssetPage, Error> {
        self.search_page(page, json!({})).await
    }

    /// One page of the assets in an album, like [`Self::assets_page`].
    pub async fn album_assets_page(&self, album: &str, page: u32) -> Result<AssetPage, Error> {
        self.search_page(page, json!({ "albumIds": [checked_id(album)?] })).await
    }

    async fn search_page(&self, page: u32, mut body: Value) -> Result<AssetPage, Error> {
        body["page"] = json!(page);
        body["size"] = json!(ASSET_PAGE_SIZE);
        body["withExif"] = json!(true);
        body["withDeleted"] = json!(false);
        body["order"] = json!("asc");
        let dto: SearchDto = self.post_json("search/metadata", &body).await?;
        dto.try_into()
    }

    pub async fn asset(&self, id: &str) -> Result<AssetDetails, Error> {
        let dto: AssetDto = self.get_json(&format!("assets/{}", checked_id(id)?), &[]).await?;
        Ok(dto.into())
    }

    pub async fn albums(&self) -> Result<Vec<Album>, Error> {
        let albums: Vec<AlbumDto> = self.get_json("albums", &[]).await?;
        albums.into_iter().map(Album::try_from).collect()
    }

    /// Everyone face recognition found, including hidden people.
    pub async fn people(&self) -> Result<Vec<Person>, Error> {
        let mut people = Vec::new();
        for page in 1.. {
            let query =
                [("withHidden", "true".to_owned()), ("page", page.to_string()), ("size", PEOPLE_PAGE_SIZE.to_string())];
            let dto: PeoplePageDto = self.get_json("people", &query).await?;
            let last = !dto.has_next_page || dto.people.is_empty();
            for person in dto.people {
                people.push(Person::try_from(person)?);
            }
            if last {
                break;
            }
        }
        Ok(people)
    }

    pub async fn memories(&self) -> Result<Vec<Memory>, Error> {
        let memories: Vec<MemoryDto> = self.get_json("memories", &[]).await?;
        memories.into_iter().map(Memory::try_from).collect()
    }

    /// An image the server rendered for display, as encoded bytes.
    pub async fn media(&self, id: &str, size: MediaSize) -> Result<Vec<u8>, Error> {
        let path = format!("assets/{}/thumbnail", checked_id(id)?);
        let response = self.send(Method::GET, &path, &[("size", size.as_query().to_owned())], None).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// The profile picture of a user, as encoded bytes.
    pub async fn profile_picture(&self, user_id: &str) -> Result<Vec<u8>, Error> {
        let path = format!("users/{}/profile-image", checked_id(user_id)?);
        let response = self.send(Method::GET, &path, &[], None).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    pub async fn person_thumbnail(&self, id: &str) -> Result<Vec<u8>, Error> {
        let response = self.send(Method::GET, &format!("people/{}/thumbnail", checked_id(id)?), &[], None).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// The original file as uploaded.
    pub async fn original(&self, id: &str) -> Result<Download, Error> {
        let path = format!("assets/{}/original", checked_id(id)?);
        Ok(Download(self.send(Method::GET, &path, &[], None).await?))
    }

    /// The video in a format every player understands. `range` is the value of an HTTP `Range`
    /// header, for players that seek.
    pub async fn video(&self, id: &str, range: Option<&str>) -> Result<Download, Error> {
        let path = format!("assets/{}/video/playback", checked_id(id)?);
        let mut request = self.request(Method::GET, &path, &[])?;
        if let Some(range) = range {
            request = request.header(reqwest::header::RANGE, range);
        }
        let response = request.send().await.map_err(Error::Network)?;
        Ok(Download(check_status(response).await?))
    }

    /// Asset ids matching a description, best match first, computed by the server's model.
    /// `language` is the ISO 639-1 code of the query, for servers with a multilingual model.
    pub async fn smart_search(&self, query: &str, language: &str) -> Result<Vec<String>, Error> {
        #[derive(Deserialize)]
        struct Response {
            assets: Assets,
        }
        #[derive(Deserialize)]
        struct Assets {
            items: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            id: String,
        }
        let body = json!({ "query": query, "language": language, "size": SEARCH_PAGE_SIZE, "withDeleted": false });
        let response: Response = self.post_json("search/smart", &body).await?;
        Ok(response.assets.items.into_iter().map(|item| item.id).collect())
    }

    pub async fn update_assets(&self, ids: &[String], changes: &AssetChanges) -> Result<(), Error> {
        let mut body = serde_json::to_value(changes).map_err(|error| Error::Malformed(error.to_string()))?;
        body["ids"] = json!(checked_ids(ids)?);
        self.send(Method::PUT, "assets", &[], Some(body)).await.map(drop)
    }

    /// Moves assets to the trash, from where they can be restored.
    pub async fn trash_assets(&self, ids: &[String]) -> Result<(), Error> {
        let body = json!({ "ids": checked_ids(ids)?, "force": false });
        self.send(Method::DELETE, "assets", &[], Some(body)).await.map(drop)
    }

    /// Deletes assets for good. Only for an action the user confirmed.
    pub async fn delete_assets_permanently(&self, ids: &[String]) -> Result<(), Error> {
        let body = json!({ "ids": checked_ids(ids)?, "force": true });
        self.send(Method::DELETE, "assets", &[], Some(body)).await.map(drop)
    }

    pub async fn restore_assets(&self, ids: &[String]) -> Result<(), Error> {
        let body = json!({ "ids": checked_ids(ids)? });
        self.send(Method::POST, "trash/restore/assets", &[], Some(body)).await.map(drop)
    }

    /// Deletes everything in the trash for good. Only for an action the user confirmed.
    pub async fn empty_trash(&self) -> Result<(), Error> {
        self.send(Method::POST, "trash/empty", &[], None).await.map(drop)
    }

    pub async fn create_album(&self, name: &str, asset_ids: &[String]) -> Result<Album, Error> {
        let body = json!({ "albumName": name, "assetIds": checked_ids(asset_ids)? });
        let album: AlbumDto = self.post_json("albums", &body).await?;
        album.try_into()
    }

    pub async fn rename_album(&self, id: &str, name: &str) -> Result<(), Error> {
        let body = json!({ "albumName": name });
        self.send(Method::PATCH, &format!("albums/{}", checked_id(id)?), &[], Some(body)).await.map(drop)
    }

    /// Deletes the album; its assets stay in the library.
    pub async fn delete_album(&self, id: &str) -> Result<(), Error> {
        self.send(Method::DELETE, &format!("albums/{}", checked_id(id)?), &[], None).await.map(drop)
    }

    pub async fn add_to_album(&self, id: &str, asset_ids: &[String]) -> Result<(), Error> {
        self.album_assets(Method::PUT, id, asset_ids).await
    }

    pub async fn remove_from_album(&self, id: &str, asset_ids: &[String]) -> Result<(), Error> {
        self.album_assets(Method::DELETE, id, asset_ids).await
    }

    pub async fn rename_person(&self, id: &str, name: &str) -> Result<(), Error> {
        let body = json!({ "name": name });
        self.send(Method::PUT, &format!("people/{}", checked_id(id)?), &[], Some(body)).await.map(drop)
    }

    async fn album_assets(&self, method: Method, id: &str, asset_ids: &[String]) -> Result<(), Error> {
        #[derive(Deserialize)]
        struct Outcome {
            success: bool,
            error: Option<String>,
        }
        let path = format!("albums/{}/assets", checked_id(id)?);
        let body = json!({ "ids": checked_ids(asset_ids)? });
        let response = self.send(method, &path, &[], Some(body)).await?;
        let outcomes: Vec<Outcome> = response.json().await.map_err(|error| Error::Malformed(error.to_string()))?;
        // Adding an asset that is already in the album, or removing one that is not, is no failure.
        let failed = outcomes
            .iter()
            .filter(|outcome| !outcome.success && !matches!(outcome.error.as_deref(), Some("duplicate" | "not_found")))
            .count();
        if failed > 0 {
            return Err(Error::Server { status: 200, message: format!("{failed} assets could not be changed") });
        }
        Ok(())
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Result<T, Error> {
        let response = self.send(Method::GET, path, query, None).await?;
        response.json().await.map_err(|error| Error::Malformed(format!("{path}: {error}")))
    }

    async fn post_json<T: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T, Error> {
        let response = self.send(Method::POST, path, &[], Some(body.clone())).await?;
        response.json().await.map_err(|error| Error::Malformed(format!("{path}: {error}")))
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<Value>,
    ) -> Result<Response, Error> {
        let mut request = self.request(method, path, query)?;
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(Error::Network)?;
        check_status(response).await
    }

    fn request(&self, method: Method, path: &str, query: &[(&str, String)]) -> Result<RequestBuilder, Error> {
        if self.access == Access::ReadOnly && changes_server(&method, path) {
            return Err(Error::ReadOnly);
        }
        let url =
            self.base.join(&format!("api/{path}")).map_err(|error| AddressProblem::Malformed(error.to_string()))?;
        Ok(self.http.request(method, url).header("x-api-key", self.key.expose()).query(query))
    }
}

/// A response body read in chunks, for files too large to hold in memory.
#[derive(Debug)]
pub struct Download(Response);

impl Download {
    #[must_use]
    pub fn content_length(&self) -> Option<u64> {
        self.0.content_length()
    }

    /// The next part of the body, `None` at the end.
    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.0.chunk().await.map_err(Error::Network)?.map(|bytes| bytes.to_vec()))
    }

    /// The response as it came, with the body still streaming, to hand on to another client.
    #[must_use]
    pub fn into_response(self) -> http::Response<reqwest::Body> {
        self.0.into()
    }
}

async fn check_status(response: Response) -> Result<Response, Error> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    match status {
        StatusCode::UNAUTHORIZED => Err(Error::Unauthorized),
        StatusCode::FORBIDDEN => Err(Error::Forbidden),
        StatusCode::NOT_FOUND => Err(Error::NotFound),
        _ => {
            #[derive(Deserialize)]
            struct Message {
                message: Value,
            }
            let text = response.text().await.unwrap_or_default();
            let message = serde_json::from_str::<Message>(&text).map_or_else(
                |_| text.chars().take(200).collect(),
                |body| match body.message {
                    Value::String(message) => message,
                    other => other.to_string(),
                },
            );
            Err(Error::Server { status: status.as_u16(), message })
        }
    }
}

/// Immich searches with POST, though a search changes nothing.
fn changes_server(method: &Method, path: &str) -> bool {
    *method != Method::GET && !(*method == Method::POST && path.starts_with("search/"))
}

/// Whether `id` has the form of the ids Immich hands out. Ids end up in URL and file paths, so
/// anything else is refused.
#[must_use]
pub fn is_id(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

fn checked_id(id: &str) -> Result<&str, Error> {
    if is_id(id) { Ok(id) } else { Err(Error::Malformed(format!("{id:?} is not an id"))) }
}

fn checked_ids(ids: &[String]) -> Result<Vec<&str>, Error> {
    ids.iter().map(|id| checked_id(id)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reads_and_searches_leave_the_server_unchanged() {
        assert!(!changes_server(&Method::GET, "assets"));
        assert!(!changes_server(&Method::POST, "search/smart"));
        assert!(changes_server(&Method::POST, "albums"));
        assert!(changes_server(&Method::PUT, "search/smart"));
        assert!(changes_server(&Method::DELETE, "assets"));
    }

    #[test]
    fn only_uuids_are_accepted_as_ids() {
        assert!(checked_id("0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6d").is_ok());
        for id in ["", "../users/me", "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6", "0b6c9a3e/8f2d-4a71-9c55-1e2f3a4b5c6d"] {
            assert!(checked_id(id).is_err(), "{id:?}");
        }
    }
}
