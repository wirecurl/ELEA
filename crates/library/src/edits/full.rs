//! Photos with all their pixels, to be looked at closely.

use elea_editing::Picture;
use uuid::Uuid;

use crate::elea::{Client, Error as EleaError, code};
use crate::media::MediaKind;
use crate::store::rendition_version;
use crate::{Backend, Error, Library, Result, elea_id};

/// A picture in full size, or why there is none now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FullSize {
    /// As a file.
    File(Vec<u8>),
    /// The server is making it: it can be asked for again in a moment.
    Making,
    /// The server has yet to draw the edit of the photo.
    NotDrawn,
}

impl Library {
    /// All pixels of what a photo shows, or with `unedited` of what it is without its edit. Those are in its file as it
    /// was uploaded, if its MIME type is one of `types`, or else in what the server makes of that. Refused with
    /// [`Error::Unsupported`] on Immich. Blocks; call it from a worker thread.
    pub fn full_size(&self, key: i64, unedited: bool, types: &[String]) -> Result<FullSize> {
        let photo = self.photo_source(key)?;
        let (resource, is_file) = match (photo.edits.picture(), photo.rendering) {
            (Picture::Turned(_) | Picture::Made(_), _) if !unedited => return Ok(FullSize::NotDrawn),
            (Picture::Drawn, Some(rendering)) if !unedited => (rendering, false),
            _ => (photo.file.ok_or(Error::Unsupported)?, true),
        };
        // The file never changes, but the server may develop a RAW anew, which its small pictures tell.
        let made_version = format!("{resource} made {}", photo.file_version);
        let version = |made: bool| Some(rendition_version(Some(if made { &made_version } else { &resource })));
        let good: &[bool] = match (is_file, types) {
            (false, _) => &[false],
            (true, []) => &[true],
            (true, _) => &[false, true],
        };
        for made in good {
            if let Some(bytes) = self.inner.media.read(MediaKind::Full, &photo.id, version(*made))? {
                return Ok(FullSize::File(bytes));
            }
        }
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let (asset, resource) = (elea_id(&photo.id)?, elea_id(&resource)?);
        let fetch = async {
            if !is_file || is_of(client, asset, resource, types).await? {
                return Ok((client.file(asset, resource).await?, false));
            }
            Ok::<_, EleaError>((client.unedited(asset, resource).await?, true))
        };
        let (bytes, made) = match self.inner.runtime.block_on(fetch) {
            Err(error) if error.code() == Some(code::NOT_READY) => return Ok(FullSize::Making),
            fetched => self.inner.noting(client, fetched)?,
        };
        self.inner.keep_media(&session, MediaKind::Full, &photo.id, version(made), &bytes)?;
        Ok(FullSize::File(bytes))
    }
}

/// Whether a file of a photo has one of these MIME types. Of a RAW most apps read no more than a small picture.
async fn is_of(client: &Client, asset: Uuid, resource: Uuid, types: &[String]) -> std::result::Result<bool, EleaError> {
    if types.is_empty() {
        return Ok(false);
    }
    let files = client.asset(asset).await?.resources;
    let file = files.into_iter().find(|file| file.id == resource && !file.camera_raw);
    Ok(file.and_then(|file| file.mime_type).is_some_and(|mime_type| types.contains(&mime_type)))
}
