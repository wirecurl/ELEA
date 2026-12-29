//! What of an asset comes to somebody it is shown to through an album, by a link or as a member, rather than through a
//! library of theirs. Of an edited photo that is the edited picture, and of a trimmed video its part, and nothing else:
//! what was cut away may have been cut away on purpose. A video plays without what else its file tells, such as the
//! place, unless they may download the original. Every function takes the check that the asset shows to the one who
//! asks, and how urgent it is what has to be made for them.

use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use rusqlite::Connection;
use uuid::Uuid;

use super::assets::{Picture, edited, media_type, render, rendition, serve};
use super::trims;
use super::video::{Gets, play};
use crate::db;
use crate::derived::Rendition;
use crate::error::Error;
use crate::jobs::Priority;
use crate::state::AppState;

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
    priority: Priority,
    request: Request,
    gets: impl FnOnce(&Connection) -> rusqlite::Result<Option<Gets>> + Send + 'static,
) -> Result<Response, Error> {
    play(state, asset, priority, request, move |conn| {
        let gets = gets(conn)?.ok_or_else(|| Error::not_found("asset_not_found"))?;
        if db::edits::settings(conn, asset)?.is_some() {
            return Err(Error::not_found("video_not_found"));
        }
        Ok(gets)
    })
    .await
}

/// The original as a download, of an edited photo the edited picture in full size and of a trimmed video its part,
/// unless `check` refuses.
pub(super) async fn original(
    state: &AppState,
    asset: Uuid,
    priority: Priority,
    request: Request,
    check: impl FnOnce(&Connection) -> Result<(), Error> + Send + 'static,
) -> Result<Response, Error> {
    let derived = state.derived().clone();
    let (source, edited, part) = state
        .store()
        .read(move |conn| {
            check(conn)?;
            let shown = db::assets::display_source(conn, asset)?.ok_or_else(|| Error::not_found("asset_not_found"))?;
            let edited = edited(conn, &derived, asset, None, Picture::EditedOnly)?;
            Ok::<_, Error>((shown, edited, trims::Part::of(conn, asset)?))
        })
        .await?;
    let (mut response, mime_type, filename) = if let Some(part) = part {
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
        let Some(served) = serve(&state.storage().original_path(source.sha256), request).await else {
            return Err(Error::internal(format!("the original {} is missing", source.sha256)));
        };
        (served, source.mime_type, source.filename)
    };
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type(mime_type.as_deref()));
    headers.insert(header::CONTENT_DISPOSITION, attachment(asset, filename.as_deref()));
    // The asset may come to show another file, a RAW or an edit, under the same address.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    Ok(response)
}

/// A download named after the asset, keeping only the extension of the original file name.
fn attachment(asset: Uuid, filename: Option<&str>) -> HeaderValue {
    let extension = filename
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, extension)| extension)
        .filter(|extension| (1..=8).contains(&extension.len()) && extension.bytes().all(|b| b.is_ascii_alphanumeric()));
    let name = match extension {
        Some(extension) => format!("{asset}.{}", extension.to_ascii_lowercase()),
        None => asset.to_string(),
    };
    match HeaderValue::try_from(format!("attachment; filename=\"{name}\"")) {
        Ok(value) => value,
        // A UUID and ASCII letters and digits make a valid header.
        Err(error) => unreachable!("invalid content disposition: {error}"),
    }
}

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
            assert_eq!(attachment(id, filename), format!("attachment; filename=\"{expected}\""), "{filename:?}");
        }
    }
}
