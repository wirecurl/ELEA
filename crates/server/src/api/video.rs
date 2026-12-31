//! Video playback: the light version, or the original when the client decodes it. An asset plays the video it shows, or
//! the motion video of a Live Photo, which may lie inside the photo's own file.

use std::path::{Path as FilePath, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_media::{AudioCodec, Playback, VideoCodec};
use elea_protocol::ErrorBody;
use rusqlite::Connection;
use uuid::Uuid;

use super::assets::media_type;
use super::clip;
use super::originals::lend;
use crate::auth::Auth;
use crate::db;
use crate::db::assets::VideoSource;
use crate::db::jobs::Status;
use crate::error::Error;
use crate::extract::Path;
use crate::jobs::bare::{Origin, needs};
use crate::jobs::{self, BareVideo, CutVideo, Job, Priority, Transcode};
use crate::state::AppState;

/// How long a client waits before it asks again for a transcode being made.
const RETRY_AFTER_SECONDS: &str = "1";
/// How long after its last use a file made for others is marked as used again, well before the hour after which it may
/// go.
const USED_AGAIN: Duration = Duration::from_secs(10 * 60);
const VIDEO: HeaderValue = HeaderValue::from_static("video/mp4");
/// Set on an original that is not light, so that a client which shows the light version knows of a better one.
const HAS_LIGHT_VERSION: HeaderName = HeaderName::from_static("elea-has-light-version");

#[utoipa::path(
    get,
    operation_id = "asset_video",
    path = "/api/assets/{id}/video",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The asset"),
        ("codecs" = String, Query, description = "The codecs the client decodes, comma-separated, from `h264`, `hevc`, `vp9`, `av1`, `aac`, `mp3` and `opus`; may be empty"),
        ("trim" = Option<Uuid>, Query, description = "The `renderingId` of a trimmed video, for an address that changes with every trim. Without it comes the part once it is made, and the whole video before"),
        ("whole" = Option<bool>, Query, description = "`true` asks for the whole of a trimmed video, to trim it anew or to play its part before the server made that"),
        ("v" = Option<String>, Query, description = "Anything that makes another address of it once the asset shows something else, such as its thumbhash"),
        ("quality" = Option<String>, Query, description = "`light` asks for a video that every client plays, at once over a common connection, and for nothing else: the light version (H.264 and AAC in MP4 with the index in front, at most 1080p and about 8 Mbit/s), or the original where that is light itself. Without it comes the best the client decodes. The address with `light` never changes between the two while a video plays"),
    ),
    responses(
        (status = OK, description = "The video the asset shows, or the motion video of a Live Photo. Of a trimmed video the part alone, which every client plays, else the original, when it is MP4 or QuickTime and the client decodes its codecs, else the light version; with `quality=light` always a light one. `Range` and conditional requests are supported, `ETag` tells the files apart", content_type = "video/mp4", headers(("Elea-Has-Light-Version" = Option<String>, description = "`?1` when this is the original and a light version stands in for it"))),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = NOT_MODIFIED, description = "The video is the one the client has"),
        (status = ACCEPTED, description = "The light version is being made; ask again after `Retry-After` seconds. The body is empty"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `video_not_found` when the asset shows a photo without motion or another part than asked for; `rendition_unavailable` when the video cannot be read or no light version can be made", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server for the light version, which is made once there is; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
        (status = PRECONDITION_FAILED, description = "The file is no longer the one `If-Match` names"),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
    )
)]
pub(super) async fn video(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    play(&state, asset, Asker::User, request, move |conn| {
        if db::assets::is_visible(conn, auth.user, asset)? {
            Ok(Gets::Everything)
        } else {
            Err(Error::not_found("asset_not_found"))
        }
    })
    .await
}

/// What of a video somebody gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gets {
    /// All of its file, also what a trim took away.
    Everything,
    /// The part a trim left, and its file without one.
    Shown,
    /// The picture and the sound of that, and nothing else that the file tells, such as the place.
    Bare,
}

/// For whom something is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asker {
    User,
    /// Somebody who opened the link with this id and looks at what it shows.
    Guest(Uuid),
    /// The same, to download it.
    Saving(Uuid),
}

impl Asker {
    pub fn priority(self) -> Priority {
        match self {
            Self::User => Priority::Upload,
            // Whoever added something of their own comes first.
            Self::Guest(_) | Self::Saving(_) => Priority::Arrived,
        }
    }
}

/// Plays what `check` grants of the video of an asset.
pub(super) async fn play(
    state: &AppState,
    asset: Uuid,
    asker: Asker,
    request: Request,
    check: impl FnOnce(&Connection) -> Result<Gets, Error> + Send + 'static,
) -> Result<Response, Error> {
    let wish = wish(request.uri().query())?;
    let video = find(state, asset, asker, wish, request.headers(), check).await?;
    Ok(video.unwrap_or_else(|| {
        let headers = [(header::RETRY_AFTER, RETRY_AFTER_SECONDS), (header::CACHE_CONTROL, "no-store")];
        (StatusCode::ACCEPTED, headers, Body::empty()).into_response()
    }))
}

/// The video of an asset as a guest of `link` downloads it, which is how it plays for them; `None` while it is made.
pub(super) async fn save(
    state: &AppState,
    asset: Uuid,
    link: Uuid,
    request: &HeaderMap,
    check: impl FnOnce(&Connection) -> Result<(), Error> + Send + 'static,
) -> Result<Option<Response>, Error> {
    let wish = Wish { playback: Playback::default(), light: true, extent: Extent::Shown };
    find(state, asset, Asker::Saving(link), wish, request, move |conn| check(conn).map(|()| Gets::Bare)).await
}

/// `None` while the video is made.
async fn find(
    state: &AppState,
    asset: Uuid,
    asker: Asker,
    Wish { playback, light, extent }: Wish,
    request: &HeaderMap,
    check: impl FnOnce(&Connection) -> Result<Gets, Error> + Send + 'static,
) -> Result<Option<Response>, Error> {
    let (source, gets, played) = state
        .store()
        .read(move |conn| {
            let gets = check(conn)?;
            let source = db::assets::video_source(conn, asset)?.ok_or_else(|| Error::not_found("video_not_found"))?;
            Ok::<_, Error>((source, gets, played(conn, asset, gets, extent)?))
        })
        .await?;
    let derived = state.derived();
    let job = Job::CutVideo(CutVideo { asset });
    match played {
        Played::Whole => {}
        Played::Nothing => return prepare(state, job, asker, None, 0).await.map(|()| None),
        Played::Part(id) => {
            let made = derived.trimmed_path(asset, id, None);
            if let Some(response) = transcoded(&made, request).await {
                return Ok(Some(response));
            }
            return prepare(state, job, asker, Some(made), 0).await.map(|()| None);
        }
    }
    if gets == Gets::Bare {
        return bare(state, asset, &source, asker, request).await;
    }
    let made = derived.transcode_path(asset, source.sha256);
    if light {
        // Neither needs a look into the original, which takes ffprobe longer than all the rest.
        if let Some(response) = transcoded(&made, request).await {
            return Ok(Some(response));
        }
        let is_marked = tokio::fs::try_exists(derived.light_original_path(asset, source.sha256));
        if is_marked.await.map_err(Error::internal)? {
            return original(state, &source, request).await.map(Some);
        }
    }
    let path = state.storage().original_path(source.sha256);
    let look = async { state.probes().get(state.media(), source.sha256, &path, source.clip).await.map_err(unreadable) };
    let probe = match state.storage().reach().using(look).await {
        // The light one is better than nothing.
        Err(Error::OriginalsAway) => {
            return transcoded(&made, request).await.map(Some).ok_or(Error::OriginalsAway);
        }
        probe => probe?,
    };
    // A light one is H.264 and AAC in MP4 already, which no transcode would change.
    if probe.is_light() {
        return original(state, &source, request).await.map(Some);
    }
    if !light {
        if !elea_media::needs_transcode(&probe, &playback) {
            let mut response = original(state, &source, request).await?;
            response.headers_mut().insert(HAS_LIGHT_VERSION, HeaderValue::from_static("?1"));
            return Ok(Some(response));
        }
        for path in [&made, &derived.first_transcode_path(asset, source.sha256)] {
            if let Some(response) = transcoded(path, request).await {
                return Ok(Some(response));
            }
        }
    }
    prepare(state, Job::Transcode(Transcode { asset }), asker, Some(made), 0).await.map(|()| None)
}

/// The light version without anything its file tells beside the picture and the sound. Nothing stands in for it while
/// it is made or when it cannot be.
async fn bare(
    state: &AppState,
    asset: Uuid,
    source: &VideoSource,
    asker: Asker,
    request: &HeaderMap,
) -> Result<Option<Response>, Error> {
    let made = state.derived().bare_path(asset, source.sha256);
    if let Some(response) = kept(&made, VIDEO, request).await {
        return Ok(Some(response));
    }
    let look = async { Origin::of(state, asset, source).await.map_err(unreadable) };
    let light = match state.storage().reach().using(look).await? {
        Origin::Kept { size, .. } | Origin::Original { size, .. } => {
            let job = Job::BareVideo(BareVideo { asset });
            return prepare(state, job, asker, Some(made), size).await.map(|()| None);
        }
        Origin::Light(light) => {
            if let Some(response) = transcoded(&light, request).await {
                return Ok(Some(response));
            }
            light
        }
        Origin::Unmade(light) => light,
    };
    prepare(state, Job::Transcode(Transcode { asset }), asker, Some(light), 0).await.map(|()| None)
}

/// What of a trimmed video to play.
enum Played {
    Whole,
    Part(Uuid),
    /// Of the part alone, which is not made yet.
    Nothing,
}

fn played(conn: &Connection, asset: Uuid, gets: Gets, extent: Extent) -> Result<Played, Error> {
    let is_trimmed = db::trims::current(conn, asset)?.is_some();
    let made = db::trims::ready(conn, asset)?.map(|made| made.id);
    let sees_all = !is_trimmed || gets == Gets::Everything;
    match (extent, made) {
        (Extent::Whole, _) | (Extent::Shown, None) if sees_all => Ok(Played::Whole),
        (Extent::Shown, None) => Ok(Played::Nothing),
        (Extent::Shown, Some(id)) => Ok(Played::Part(id)),
        (Extent::Trim(wanted), Some(id)) if wanted == id => Ok(Played::Part(id)),
        (Extent::Whole | Extent::Trim(_), _) => Err(Error::not_found("video_not_found")),
    }
}

/// The original of the video, as it was stored.
async fn original(state: &AppState, source: &VideoSource, request: &HeaderMap) -> Result<Response, Error> {
    let VideoSource { sha256, clip, mime_type } = source;
    let (etag, mime_type) = match clip {
        // The bytes never change under one hash, but another version may find the clip elsewhere.
        Some(clip) => (format!("\"{sha256}-{}-{}\"", clip.offset, clip.length), Some("video/mp4")),
        None => (format!("\"{sha256}\""), mime_type.as_deref()),
    };
    let (path, clip, request) = (state.storage().original_path(*sha256), *clip, request.clone());
    let missing = Error::internal(format!("the original {sha256} is missing"));
    let mut response = lend(state, missing, async move { clip::serve(&path, clip, &etag, &request).await }).await?;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type(mime_type));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    Ok(revalidated(response))
}

/// The transcode at `path`, if it is there.
async fn transcoded(path: &FilePath, request: &HeaderMap) -> Option<Response> {
    // One that is made again may have other bytes.
    let modified = tokio::fs::metadata(path).await.ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let etag = format!("\"{}-{:x}\"", path.file_stem()?.to_str()?, modified.as_nanos());
    made(path, &etag, VIDEO, request).await
}

/// The file made for others at `path`, if it is there. It stays for as long as somebody uses it now and then, so that
/// it never goes while it plays.
pub(super) async fn kept(path: &FilePath, media_type: HeaderValue, request: &HeaderMap) -> Option<Response> {
    let file = tokio::fs::metadata(path).await.ok()?;
    if file.modified().ok()?.elapsed().is_ok_and(|unused| unused > USED_AGAIN) {
        let used = path.to_owned();
        let marked = tokio::task::spawn_blocking(move || {
            std::fs::File::options().write(true).open(used)?.set_modified(SystemTime::now())
        });
        if let Ok(Err(error)) = marked.await {
            tracing::warn!(%error, "a file that is used may go as if it were not");
        }
    }
    // Its time changes, so the length has to tell it from one made anew.
    let etag = format!("\"{}-{:x}\"", path.file_stem()?.to_str()?, file.len());
    made(path, &etag, media_type, request).await
}

async fn made(path: &FilePath, etag: &str, media_type: HeaderValue, request: &HeaderMap) -> Option<Response> {
    let mut response = clip::serve(path, None, etag, request).await?;
    response.headers_mut().insert(header::CONTENT_TYPE, media_type);
    Some(revalidated(response))
}

/// Has the file made that `job` makes, at `made` if that is known, for `asker`. A file made for others has about `size`
/// bytes; 0 stands for any other.
pub(super) async fn prepare(
    state: &AppState,
    job: Job,
    asker: Asker,
    made: Option<PathBuf>,
    size: u64,
) -> Result<(), Error> {
    let admitted = admits(state, asker, size).await?;
    let waits = jobs::is_kept_from(state, &job);
    let priority = asker.priority();
    let guest_work = state.clone();
    // Status and queueing share one write transaction: a job that finished in between has left its file, so two
    // requests never queue the same work twice.
    let queued = state
        .store()
        .write(move |tx| {
            let status = jobs::status(tx, &job)?;
            match status {
                Status::Failed => return Err(Error::not_found("rendition_unavailable")),
                Status::Queued { .. } if jobs::waits_behind(status, priority) => {
                    jobs::raise(tx, &job, priority)?;
                }
                Status::Queued { .. } | Status::Running => return Ok(false),
                Status::Absent => {
                    if let Some(made) = &made
                        && made.try_exists().map_err(Error::internal)?
                    {
                        return Ok(false);
                    }
                    // What waits already or is being made is not refused.
                    if !admitted {
                        return Err(Error::InsufficientStorage);
                    }
                    if let Asker::Guest(link) | Asker::Saving(link) = asker {
                        guest_work.guest_work().admit(tx, link, &job)?;
                    }
                    jobs::enqueue(tx, &job, priority)?;
                }
            }
            Ok(true)
        })
        .await?;
    if queued {
        // Raised, it may start beside a transcode that nobody waits for.
        state.jobs_queued();
    }
    // It stays queued, but nobody should wait for it.
    if waits {
        return Err(Error::OriginalsAway);
    }
    if state.space().fits_derived(needs(size)).await { Ok(()) } else { Err(Error::InsufficientStorage) }
}

/// Whether a file of about `size` bytes more may be made for `asker`. What is made for guests has its share of the
/// space, which never keeps anything from a member.
async fn admits(state: &AppState, asker: Asker, size: u64) -> Result<bool, Error> {
    match asker {
        Asker::User => return Ok(true),
        Asker::Saving(_) if state.space().check_guest_copy(needs(size)).await.is_err() => return Ok(false),
        // Any other file than one made for others lies elsewhere.
        Asker::Guest(_) | Asker::Saving(_) if size == 0 => return Ok(true),
        Asker::Guest(_) | Asker::Saving(_) => {}
    }
    let (derived, most) = (state.derived().clone(), state.space().most_bare().await);
    let fits = tokio::task::spawn_blocking(move || derived.bare_would_fit(most, size)).await;
    fits.map_err(Error::internal)?.map_err(Error::internal)
}

/// The URL serves whatever the asset shows now, so clients revalidate.
fn revalidated(mut response: Response) -> Response {
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    response
}

/// What a client asks for.
#[derive(Debug, PartialEq, Eq)]
struct Wish {
    playback: Playback,
    /// Only a light video will do, and the client will find another if there is none.
    light: bool,
    extent: Extent,
}

/// How much of a trimmed video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extent {
    /// The part, or all of it before that is made for those who may see it.
    Shown,
    /// The part that was made under this id.
    Trim(Uuid),
    Whole,
}

/// Reads the query, which stands in for headers, because `<video src>` sends none.
fn wish(query: Option<&str>) -> Result<Wish, Error> {
    let (mut codecs, mut light, mut extent, mut version) = (None, false, Extent::Shown, None);
    for pair in query.unwrap_or_default().split('&').filter(|pair| !pair.is_empty()) {
        match pair.split_once('=') {
            Some(("codecs", value)) if codecs.is_none() => codecs = Some(value),
            Some(("quality", "light")) if !light => light = true,
            Some(("whole", "true")) if extent == Extent::Shown => extent = Extent::Whole,
            Some(("trim", id)) if extent == Extent::Shown => {
                let id = id.parse().map_err(|_| Error::invalid_request("trim names the video made of a part"))?;
                extent = Extent::Trim(id);
            }
            Some(("v", value)) if version.is_none() => version = Some(value),
            _ => {
                return Err(Error::invalid_request(
                    "the query takes codecs, quality=light, trim or whole=true, and v, once, and nothing else",
                ));
            }
        }
    }
    let codecs = codecs.ok_or_else(|| Error::invalid_request("codecs must list the codecs the client decodes"))?;
    let mut playback = Playback::default();
    for name in codecs.replace("%2C", ",").replace("%2c", ",").split(',').filter(|name| !name.is_empty()) {
        match name {
            "h264" => playback.video.push(VideoCodec::H264),
            "hevc" => playback.video.push(VideoCodec::Hevc),
            "vp9" => playback.video.push(VideoCodec::Vp9),
            "av1" => playback.video.push(VideoCodec::Av1),
            "aac" => playback.audio.push(AudioCodec::Aac),
            "mp3" => playback.audio.push(AudioCodec::Mp3),
            "opus" => playback.audio.push(AudioCodec::Opus),
            _ => return Err(Error::invalid_request("codecs are h264, hevc, vp9, av1, aac, mp3 and opus")),
        }
    }
    Ok(Wish { playback, light, extent })
}

/// A video ffprobe cannot read is unavailable; a missing tool or file is the server's fault.
fn unreadable(error: elea_media::Error) -> Error {
    match error {
        elea_media::Error::Failed { .. }
        | elea_media::Error::Output { .. }
        | elea_media::Error::Unreadable { .. }
        | elea_media::Error::Unsupported { .. }
        | elea_media::Error::Undeveloped(_)
        | elea_media::Error::NotXmp
        | elea_media::Error::NoVideoStream => Error::not_found("rendition_unavailable"),
        elea_media::Error::ToolMissing { .. }
        | elea_media::Error::Spawn { .. }
        | elea_media::Error::Timeout { .. }
        | elea_media::Error::NotAFile { .. }
        | elea_media::Error::UnsafePath { .. }
        | elea_media::Error::UnknownLook(_)
        | elea_media::Error::MissingSubject(_)
        | elea_media::Error::Io(_) => Error::internal(error),
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode, header};
    use elea_media::{AudioCodec, VideoCodec};
    use uuid::Uuid;

    use super::{Extent, Wish, wish};
    use crate::storage::Sha256;
    use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

    /// Uploads the test video, 2 s of H.264 in MP4 without sound, and returns its asset.
    async fn video_asset(app: &TestApp, session: &Session) -> Uuid {
        let dir = tempfile::tempdir().expect("temporary directory");
        app.upload(session, "video", &fixtures::video(dir.path(), "a.mp4")).await
    }

    /// Uploads the test video in HEVC, which has a light version, and returns its asset.
    async fn heavy_asset(app: &TestApp, session: &Session) -> Uuid {
        let dir = tempfile::tempdir().expect("temporary directory");
        app.upload(session, "video", &fixtures::heavy_video(dir.path(), "a.mp4")).await
    }

    async fn sha256(app: &TestApp) -> Sha256 {
        app.query_text("SELECT blob_sha256 FROM resources WHERE kind = 'video'").await.parse().expect("hash")
    }

    /// Writes `bytes` as what a transcode left at `path`.
    fn leave(path: &std::path::Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(path, bytes).expect("transcode");
    }

    /// How many light versions are to be made, for which somebody waits.
    async fn awaited(app: &TestApp) -> i64 {
        app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode' AND priority = 0", []).await
    }

    async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
        app.send(request(Method::GET, uri).session(session).empty()).await
    }

    fn error(response: &TestResponse) -> (StatusCode, String) {
        (response.status, response.error())
    }

    #[test]
    fn reads_the_codecs_a_client_decodes() {
        let Wish { playback, light, extent } =
            wish(Some("codecs=h264,hevc%2Cvp9%2cav1,aac,mp3,opus,&quality=light&v=a%2Fb")).expect("codecs");
        assert_eq!((light, extent), (true, Extent::Shown));
        assert_eq!(playback.video, [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Vp9, VideoCodec::Av1]);
        assert_eq!(playback.audio, [AudioCodec::Aac, AudioCodec::Mp3, AudioCodec::Opus]);
        let nothing = Wish { playback: elea_media::Playback::default(), light: false, extent: Extent::Shown };
        assert_eq!(wish(Some("codecs=")).expect("none"), nothing);
        let id = Uuid::now_v7();
        assert_eq!(wish(Some(&format!("codecs=&trim={id}"))).expect("a part").extent, Extent::Trim(id));
        assert_eq!(wish(Some("codecs=&whole=true")).expect("all").extent, Extent::Whole);
        for query in [
            None,
            Some(""),
            Some("codecs=h265"),
            Some("codecs=H264"),
            Some("codecs=h264&codecs=aac"),
            Some("codecs=h264&x=1"),
            Some("codecs"),
            Some("quality=light"),
            Some("codecs=h264&quality=original"),
            Some("codecs=h264&quality=light&quality=light"),
            Some("codecs=h264&whole=false"),
            Some("codecs=h264&whole=true&whole=true"),
            Some("codecs=h264&trim=1"),
            Some("codecs=h264&v=1&v=2"),
        ] {
            assert!(wish(query).is_err(), "{query:?}");
        }
    }

    #[tokio::test]
    async fn plays_the_original_when_the_client_decodes_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let uri = format!("/api/assets/{asset}/video?codecs=h264,aac");

        let whole = get(&app, &anna, &uri).await;
        let part = app.send(request(Method::GET, &uri).session(&anna).header(header::RANGE, "bytes=0-9").empty()).await;

        assert_eq!(whole.status, StatusCode::OK);
        let sha256 = app.query_text("SELECT blob_sha256 FROM resources").await;
        let original =
            std::fs::read(app.state().storage().original_path(sha256.parse().expect("hash"))).expect("original");
        assert_eq!(whole.body, original);
        assert_eq!(whole.headers[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(whole.headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(whole.headers[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
        assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &original[..10]));
        assert_eq!(whole.headers.get("elea-has-light-version"), None, "it is light itself");
        assert_eq!(awaited(&app).await, 0);
    }

    #[tokio::test]
    async fn a_live_photo_plays_its_motion_video() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let video = fixtures::heavy_video(dir.path(), "a.mov");
        let asset = app.live_photo_with(&token, &video).await;
        let motion = std::fs::read(&video).expect("motion video");

        let original = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=hevc")).await;
        let queued = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=vp9")).await;
        leave(&app.state().derived().transcode_path(asset, sha256(&app).await), b"transcoded");
        let transcode = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=vp9")).await;

        assert_eq!((original.status, &original.body[..]), (StatusCode::OK, &motion[..]));
        assert_eq!(queued.status, StatusCode::ACCEPTED);
        assert_eq!((transcode.status, &transcode.body[..]), (StatusCode::OK, &b"transcoded"[..]));
    }

    #[tokio::test]
    async fn a_live_photo_plays_the_edit_of_its_motion_video() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let asset = app.live_photo(&token).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = fixtures::video(dir.path(), "edit.mp4");
        fixtures::tag(&path, &["-Comment=edited"]);
        app.upload_from_app(&token, "fullSizePairedVideo", "L1/001", &path).await;

        let played = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264")).await;

        assert_eq!((played.status, &played.body[..]), (StatusCode::OK, &std::fs::read(&path).expect("edit")[..]));
    }

    #[tokio::test]
    async fn a_motion_photo_plays_the_clip_inside_its_file() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let (path, offset) = fixtures::motion_photo(dir.path(), "a.jpg", 0);
        let clip = std::fs::read(&path).expect("photo")[offset..].to_vec();
        let asset = app.upload(&anna, "photo", &path).await;
        let uri = format!("/api/assets/{asset}/video?codecs=h264");
        let ask = |headers: &[(header::HeaderName, &str)]| {
            let get = request(Method::GET, &uri).session(&anna);
            app.send(headers.iter().fold(get, |get, (name, value)| get.header(name.clone(), value)).empty())
        };

        let whole = ask(&[]).await;
        assert_eq!((whole.status, &whole.body[..]), (StatusCode::OK, &clip[..]));
        assert_eq!(whole.headers[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(whole.headers[header::CONTENT_LENGTH], clip.len().to_string());
        assert_eq!(whole.headers[header::ACCEPT_RANGES], "bytes");
        assert_eq!(whole.headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(whole.headers[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
        assert_eq!(whole.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");

        let size = clip.len();
        for (range, first, last) in [
            ("bytes=0-".to_owned(), 0, size - 1),
            ("bytes=4-7".to_owned(), 4, 7),
            ("bytes=-9".to_owned(), size - 9, size - 1),
            (format!("bytes=100-{}", size + 100), 100, size - 1),
        ] {
            let part = ask(&[(header::RANGE, &range)]).await;
            assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &clip[first..=last]), "{range}");
            assert_eq!(part.headers[header::CONTENT_RANGE], format!("bytes {first}-{last}/{size}"));
            assert_eq!(part.headers[header::CONTENT_LENGTH], (last - first + 1).to_string());
        }
        for range in [format!("bytes={size}-"), "bytes=7-4".to_owned(), "bytes=0-1,3-4".to_owned(), "x".to_owned()] {
            let refused = ask(&[(header::RANGE, &range)]).await;
            assert_eq!((refused.status, refused.body.len()), (StatusCode::RANGE_NOT_SATISFIABLE, 0), "{range}");
            assert_eq!(refused.headers[header::CONTENT_RANGE], format!("bytes */{size}"));
        }

        let etag = whole.headers[header::ETAG].to_str().expect("an ETag").to_owned();
        let same = ask(&[(header::IF_NONE_MATCH, &format!("\"x\", W/{etag}"))]).await;
        assert_eq!((same.status, same.body.len()), (StatusCode::NOT_MODIFIED, 0));
        assert_eq!(ask(&[(header::IF_NONE_MATCH, "\"x\"")]).await.status, StatusCode::OK);
        let part = ask(&[(header::RANGE, "bytes=0-1"), (header::IF_RANGE, &etag)]).await;
        assert_eq!((part.status, part.body.len()), (StatusCode::PARTIAL_CONTENT, 2));
        let other = ask(&[(header::RANGE, "bytes=0-1"), (header::IF_RANGE, "\"x\"")]).await;
        assert_eq!((other.status, other.body.len()), (StatusCode::OK, size));
        assert_eq!(ask(&[(header::IF_MATCH, &etag)]).await.status, StatusCode::OK);
        let gone = ask(&[(header::RANGE, "bytes=0-1"), (header::IF_MATCH, "\"x\"")]).await;
        assert_eq!((gone.status, gone.body.len()), (StatusCode::PRECONDITION_FAILED, 0));
        assert_eq!(awaited(&app).await, 0);

        let heavy = fixtures::heavy_video(dir.path(), "heavy.mp4");
        let (path, _) = fixtures::motion_photo_with(dir.path(), "b.jpg", 40, &heavy);
        let asset = app.upload(&anna, "photo", &path).await;
        let codecs = format!("/api/assets/{asset}/video?codecs=h264");
        assert_eq!(get(&app, &anna, &codecs).await.status, StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn only_the_photo_an_asset_shows_gives_it_motion() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let (path, _) = fixtures::motion_photo(dir.path(), "a.jpg", 0);
        let asset = app.upload_from_app(&token, "photo", "L1/001", &path).await;
        let live = async || {
            let detail = get(&app, &anna, &format!("/api/assets/{asset}")).await.json()["livePhoto"].clone();
            let synced = get(&app, &anna, "/api/sync").await.json()["assets"][0]["livePhoto"].clone();
            let plays = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264")).await.status;
            assert_eq!(detail, synced);
            assert_eq!(detail == true, plays == StatusCode::OK);
            detail == true
        };
        assert!(live().await);

        let edit = fixtures::picture(dir.path(), "edit.jpg", 40);
        app.upload_from_app(&token, "fullSizePhoto", "L1/001", &edit).await;
        assert!(!live().await, "the edit lost the clip");

        let (edit, _) = fixtures::motion_photo(dir.path(), "moving.jpg", 80);
        app.upload_from_app(&token, "fullSizePhoto", "L1/001", &edit).await;
        assert!(live().await, "a newer edit kept it");
    }

    #[tokio::test]
    async fn a_photo_that_lies_about_its_clip_has_no_motion() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let (path, offset) = fixtures::motion_photo(dir.path(), "a.jpg", 0);
        let photo = std::fs::read(&path).expect("photo");
        for (index, bytes) in [&photo[..offset], &photo[..photo.len() - 1], &photo[..offset + 100]].iter().enumerate() {
            let path = dir.path().join(format!("{index}.jpg"));
            std::fs::write(&path, bytes).expect("photo");
            let asset = app.upload(&anna, "photo", &path).await;

            let detail = get(&app, &anna, &format!("/api/assets/{asset}")).await.json();
            let played = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264")).await;

            assert_eq!(detail["livePhoto"], false, "{index}");
            assert_eq!(error(&played), (StatusCode::NOT_FOUND, "video_not_found".to_owned()));
        }
    }

    #[tokio::test]
    async fn a_missing_light_version_is_moved_to_the_front_and_answered_with_accepted() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = heavy_asset(&app, &anna).await;
        assert_eq!(awaited(&app).await, 0, "it waits behind what others look at");

        for query in ["codecs=vp9,opus", "codecs=", "codecs=hevc,aac&quality=light"] {
            let response = get(&app, &anna, &format!("/api/assets/{asset}/video?{query}")).await;
            assert_eq!(response.status, StatusCode::ACCEPTED, "{query}");
            assert_eq!(response.headers[header::RETRY_AFTER], "1");
            assert_eq!(response.headers[header::CACHE_CONTROL], "no-store");
            assert!(response.body.is_empty());
        }

        assert_eq!(awaited(&app).await, 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode'", []).await, 1);

        app.sql("DELETE FROM jobs", []).await;
        get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=&quality=light")).await;
        assert_eq!(awaited(&app).await, 1, "queued if nothing did so before");
    }

    #[tokio::test]
    async fn a_light_original_is_its_own_light_version() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let uri = format!("/api/assets/{asset}/video?codecs=vp9&quality=light");

        let probed = get(&app, &anna, &uri).await;
        leave(&app.state().derived().light_original_path(asset, sha256(&app).await), b"");
        let marked = get(&app, &anna, &uri).await;

        for response in [&probed, &marked] {
            assert_eq!(response.status, StatusCode::OK);
            assert_eq!(response.headers[header::ETAG], format!("\"{}\"", sha256(&app).await));
            assert_eq!(response.headers.get("elea-has-light-version"), None);
        }
        assert_eq!(probed.body, marked.body);
        assert_eq!(awaited(&app).await, 0);
    }

    #[tokio::test]
    async fn the_original_plays_beside_its_light_version_and_says_so() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = heavy_asset(&app, &anna).await;
        let original = std::fs::read(app.state().storage().original_path(sha256(&app).await)).expect("original");
        let best = format!("/api/assets/{asset}/video?codecs=h264,hevc,aac");
        let light = format!("{best}&quality=light");

        let before = get(&app, &anna, &best).await;
        assert_eq!((before.status, &before.body[..]), (StatusCode::OK, &original[..]));
        assert_eq!(before.headers["elea-has-light-version"], "?1");
        assert_eq!(get(&app, &anna, &light).await.status, StatusCode::ACCEPTED);

        leave(&app.state().derived().transcode_path(asset, sha256(&app).await), b"transcoded");
        let made = get(&app, &anna, &light).await;
        let after = get(&app, &anna, &best).await;

        assert_eq!((made.status, &made.body[..]), (StatusCode::OK, &b"transcoded"[..]));
        assert_eq!((after.status, &after.body[..]), (StatusCode::OK, &original[..]), "a playing original goes on");
        assert_ne!(made.headers[header::ETAG], after.headers[header::ETAG]);
        let undecodable = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264,aac")).await;
        assert_eq!(undecodable.body, made.body, "as for clients from before");
    }

    #[tokio::test]
    async fn a_range_never_mixes_two_versions() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = heavy_asset(&app, &anna).await;
        let derived = app.state().derived();
        let first = derived.first_transcode_path(asset, sha256(&app).await);
        leave(&first, b"of the first release");
        let uri = format!("/api/assets/{asset}/video?codecs=h264,aac");
        let resume = |condition: header::HeaderName, etag: &str| {
            let get = request(Method::GET, &uri).session(&anna);
            app.send(get.header(header::RANGE, "bytes=6-").header(condition, etag).empty())
        };

        let begun = get(&app, &anna, &uri).await;
        assert_eq!((begun.status, &begun.body[..]), (StatusCode::OK, &b"of the first release"[..]));
        let etag = begun.headers[header::ETAG].to_str().expect("an ETag").to_owned();
        let more = resume(header::IF_RANGE, &etag).await;
        assert_eq!((more.status, &more.body[..]), (StatusCode::PARTIAL_CONTENT, &b" first release"[..]));

        std::fs::remove_file(&first).expect("removed");
        leave(&derived.transcode_path(asset, sha256(&app).await), b"the light version");
        let other = resume(header::IF_RANGE, &etag).await;
        assert_eq!((other.status, &other.body[..]), (StatusCode::OK, &b"the light version"[..]), "from the start");
        assert_eq!(resume(header::IF_MATCH, &etag).await.status, StatusCode::PRECONDITION_FAILED);
        let get = request(Method::GET, &uri).session(&anna).header(header::IF_NONE_MATCH, &etag);
        assert_eq!(app.send(get.empty()).await.status, StatusCode::OK);
    }

    #[tokio::test]
    async fn serves_a_transcode_with_ranges_once_it_exists() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = heavy_asset(&app, &anna).await;
        leave(&app.state().derived().transcode_path(asset, sha256(&app).await), b"transcoded");
        let uri = format!("/api/assets/{asset}/video?codecs=vp9&quality=light");

        let whole = get(&app, &anna, &uri).await;
        let part = app.send(request(Method::GET, &uri).session(&anna).header(header::RANGE, "bytes=5-").empty()).await;
        let etag = whole.headers[header::ETAG].to_str().expect("an ETag").to_owned();
        let same =
            app.send(request(Method::GET, &uri).session(&anna).header(header::IF_NONE_MATCH, &etag).empty()).await;

        assert_eq!((whole.status, &whole.body[..]), (StatusCode::OK, &b"transcoded"[..]));
        assert_eq!(whole.headers[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(whole.headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &b"coded"[..]));
        assert_eq!((same.status, same.body.len()), (StatusCode::NOT_MODIFIED, 0));
        assert_eq!(awaited(&app).await, 0);
    }

    #[tokio::test]
    async fn a_light_version_that_failed_for_good_is_unavailable_and_the_original_still_plays() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = heavy_asset(&app, &anna).await;
        app.sql("UPDATE jobs SET state = 'failed', attempts = 5 WHERE kind = 'transcode'", []).await;

        for query in ["codecs=vp9", "codecs=hevc&quality=light"] {
            let response = get(&app, &anna, &format!("/api/assets/{asset}/video?{query}")).await;
            assert_eq!(error(&response), (StatusCode::NOT_FOUND, "rendition_unavailable".to_owned()), "{query}");
        }

        let original = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=hevc")).await;
        assert_eq!(original.status, StatusCode::OK);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode'", []).await, 1);
    }

    #[tokio::test]
    async fn only_a_visible_video_asset_plays() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let asset = video_asset(&app, &anna).await;
        let image = crate::api::assets::tests::asset(&app, &anna).await;

        let foreign = get(&app, &ben, &format!("/api/assets/{asset}/video?codecs=h264")).await;
        let unknown = get(&app, &anna, &format!("/api/assets/{}/video?codecs=h264", Uuid::now_v7())).await;
        let picture = get(&app, &anna, &format!("/api/assets/{image}/video?codecs=h264")).await;
        let malformed = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=theora")).await;
        let anonymous = app.send(request(Method::GET, &format!("/api/assets/{asset}/video?codecs=h264")).empty()).await;

        assert_eq!(error(&foreign), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        assert_eq!(error(&unknown), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        assert_eq!(error(&picture), (StatusCode::NOT_FOUND, "video_not_found".to_owned()));
        assert_eq!(error(&malformed), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
        assert_eq!(awaited(&app).await, 0);
    }

    #[tokio::test]
    async fn a_video_ffprobe_cannot_read_is_unavailable() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let sha256 = app.query_text("SELECT blob_sha256 FROM resources").await;
        std::fs::write(app.state().storage().original_path(sha256.parse().expect("hash")), b"not a video")
            .expect("damaged");

        for query in ["codecs=h264", "codecs=h264&quality=light"] {
            let response = get(&app, &anna, &format!("/api/assets/{asset}/video?{query}")).await;
            assert_eq!(error(&response), (StatusCode::NOT_FOUND, "rendition_unavailable".to_owned()), "{query}");
        }
    }
}
