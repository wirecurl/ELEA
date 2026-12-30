//! What of an asset comes to somebody it is shown to through an album, by a link or as a member, rather than through a
//! library of theirs. Of an edited photo that is the edited picture, and of a trimmed video its part, and nothing else:
//! what was cut away may have been cut away on purpose. A video plays without what else its file tells, such as the
//! place, unless they may download the original. Every function takes the check that the asset shows to the one who
//! asks, and for whom what is missing has to be made.

use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use rusqlite::Connection;
use uuid::Uuid;

use super::assets::{Picture, edited, media_type, not_ready, render, rendition, serve};
use super::originals::lend;
use super::video::{self, Asker, Gets, play};
use super::{clip, trims};
use crate::copies::subject;
use crate::db;
use crate::derived::Rendition;
use crate::error::Error;
use crate::jobs::{BarePhoto, DrawEdit, Job, Priority, bare};
use crate::state::AppState;

const PHOTO: HeaderValue = HeaderValue::from_static("image/jpeg");
const VIDEO: HeaderValue = HeaderValue::from_static("video/mp4");

pub(super) async fn image(
    state: &AppState,
    asset: Uuid,
    size: Rendition,
    priority: Priority,
    request: Request,
    visible: impl Fn(&Connection) -> rusqlite::Result<bool> + Clone + Send + 'static,
) -> Result<Response, Error> {
    rendition(state, asset, size, Picture::EditedOnly, priority, request, visible).await
}

/// The video or the motion of a Live Photo, unless that was edited: the motion would show what a crop took away. `gets`
/// says what of it they get; `None` when the asset does not show.
pub(super) async fn video(
    state: &AppState,
    asset: Uuid,
    asker: Asker,
    request: Request,
    gets: impl FnOnce(&Connection) -> rusqlite::Result<Option<Gets>> + Send + 'static,
) -> Result<Response, Error> {
    play(state, asset, asker, request, move |conn| {
        let gets = gets(conn)?.ok_or_else(|| Error::not_found("asset_not_found"))?;
        if db::edits::settings(conn, asset)?.is_some() {
            return Err(Error::not_found("video_not_found"));
        }
        Ok(gets)
    })
    .await
}

/// The original as a download, of an edited photo the edited picture in full size and of a trimmed video its part,
/// unless `check` refuses. That gives the name of the download without its extension.
pub(super) async fn original(
    state: &AppState,
    asset: Uuid,
    priority: Priority,
    request: Request,
    check: impl FnOnce(&Connection) -> Result<String, Error> + Send + 'static,
) -> Result<Response, Error> {
    let derived = state.derived().clone();
    let (name, source, edited, part) = state
        .store()
        .read(move |conn| {
            let name = check(conn)?;
            let shown = db::assets::display_source(conn, asset)?.ok_or_else(|| Error::not_found("asset_not_found"))?;
            let edited = edited(conn, &derived, asset, None, Picture::EditedOnly)?;
            Ok::<_, Error>((name, shown, edited, trims::Part::of(conn, asset)?))
        })
        .await?;
    let (response, mime_type, filename) = if let Some(part) = part {
        let format = part.format();
        let served = part.serve(state, asset, priority, request).await?;
        (served, Some(format.mime_type().to_owned()), Some(format!("video.{}", format.extension())))
    } else if let Some((path, job)) = edited {
        let served = match path {
            Some(path) => serve(&path, request).await,
            None => None,
        };
        let Some(served) = served else {
            return Err(render(state, job, priority).await?);
        };
        (served, Some(db::edits::MIME_TYPE.to_owned()), Some(db::edits::filename(None)))
    } else {
        let (path, etag) = (state.storage().original_path(source.sha256), format!("\"{}\"", source.sha256));
        let missing = Error::internal(format!("the original {} is missing", source.sha256));
        let answer = async move { clip::serve(&path, None, &etag, request.headers()).await };
        let served = lend(state, missing, answer).await?;
        (served, source.mime_type, source.filename)
    };
    Ok(download(response, &media_type(mime_type.as_deref()), attachment(&name, filename.as_deref())))
}

/// The same for a guest of `link` who gets no original: what the asset shows as a file made anew, which tells when that
/// was taken, by whom and whose it is, and nothing else. The first one to ask has it made.
pub(super) async fn copy(
    state: &AppState,
    asset: Uuid,
    link: Uuid,
    request: Request,
    check: impl Fn(&Connection) -> Result<String, Error> + Clone + Send + 'static,
) -> Result<Response, Error> {
    let shows = check.clone();
    let (name, subject) =
        state.store().read(move |conn| Ok::<_, Error>((check(conn)?, subject::shown(conn, asset)?))).await?;
    let subject = subject.ok_or_else(|| Error::not_found("asset_not_found"))?;
    let asker = Asker::Saving(link);
    let photo = match subject.picture {
        subject::Picture::Video(_) | subject::Picture::Part { .. } => {
            let served = video::save(state, asset, link, request.headers(), move |conn| shows(conn).map(drop)).await?;
            let served = served.ok_or_else(not_ready)?;
            return Ok(download(served, &VIDEO, attachment(&name, Some("video.mp4"))));
        }
        subject::Picture::Awaited(job) => {
            video::prepare(state, job, asker, None, 0).await?;
            return Err(not_ready());
        }
        subject::Picture::Missing => return Err(Error::not_found("rendition_unavailable")),
        subject::Picture::Photo { .. } => None,
        subject::Picture::Edited(rendering) => Some(state.derived().edited_path(asset, rendering, None)),
    };
    let Some(path) = bare::photo_path(state.derived(), asset, &subject) else {
        return Err(Error::internal(format!("no place for the photo of {asset}")));
    };
    if let Some(served) = video::kept(&path, PHOTO, request.headers()).await {
        return Ok(download(served, &PHOTO, attachment(&name, Some("photo.jpg"))));
    }
    if let Some(drawn) = photo
        && !tokio::fs::try_exists(&drawn).await.map_err(Error::internal)?
    {
        video::prepare(state, Job::DrawEdit(DrawEdit { asset }), asker, Some(drawn), 0).await?;
    } else {
        let size = subject.shown.size;
        video::prepare(state, Job::BarePhoto(BarePhoto { asset }), asker, Some(path), size).await?;
    }
    Err(not_ready())
}

fn download(mut response: Response, media_type: &HeaderValue, disposition: HeaderValue) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type.clone());
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    // The asset may come to show another file, a RAW or an edit, under the same address.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    response
}

/// A download called `name`, keeping only the extension of the original file name.
fn attachment(name: &str, filename: Option<&str>) -> HeaderValue {
    let extension = filename
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, extension)| extension)
        .filter(|extension| (1..=8).contains(&extension.len()) && extension.bytes().all(|b| b.is_ascii_alphanumeric()));
    let name = match extension {
        Some(extension) => format!("{name}.{}", extension.to_ascii_lowercase()),
        None => name.to_owned(),
    };
    match HeaderValue::try_from(format!("attachment; filename=\"{name}\"")) {
        Ok(value) => value,
        // UUIDs, times and ASCII letters and digits make a valid header.
        Err(error) => unreachable!("invalid content disposition: {error}"),
    }
}

#[cfg(test)]
mod download_tests;
#[cfg(test)]
mod secrecy_tests;
#[cfg(test)]
mod video_tests;

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::attachment;

    #[test]
    fn a_download_keeps_only_a_plain_extension() {
        let id = Uuid::nil();

        for (filename, expected) in [
            (Some("IMG_0001.HEIC"), format!("{id}.heic")),
            (Some("holiday.photo.jpeg"), format!("{id}.jpeg")),
            (Some("no extension"), id.to_string()),
            (Some("evil.\"x"), id.to_string()),
            (Some("long.abcdefghi"), id.to_string()),
            (None, id.to_string()),
        ] {
            assert_eq!(
                attachment(&id.to_string(), filename),
                format!("attachment; filename=\"{expected}\""),
                "{filename:?}"
            );
        }
    }
}
