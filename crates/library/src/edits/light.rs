//! The light on the sensor behind a photo with a RAW, from which its edits start where they ask for other light.

use elea_color::Rendering;
use elea_editing::SensorLight;
use elea_protocol::{RAW_PROCESS, RAW_SINCE, SensorLight as Told};

use crate::elea::{Error as EleaError, code};
use crate::media::{self, MediaKind};
use crate::store::PhotoSource;
use crate::{Backend, Error, Library, Result, Session, elea_id};

/// What the server says of the light behind a photo.
#[derive(Debug)]
pub enum LightBehind {
    Ready(SensorLight),
    /// The server is making it: it can be asked for again in a moment.
    Making,
    /// Nothing else than before: the light that is held is still the one there is, or there is none.
    Same,
    /// No edit of the photo can start from it, also none that did.
    Refused,
    /// The server could not say.
    Unknown,
}

impl Library {
    /// The light behind a photo, if it was fetched once. The server may have made it anew since. Blocks; call it from a
    /// worker thread.
    #[must_use]
    pub fn kept_light(&self, key: i64) -> Option<SensorLight> {
        self.kept_light_of(&self.photo_source(key).ok()?)
    }

    pub(super) fn kept_light_of(&self, photo: &PhotoSource) -> Option<SensorLight> {
        if !photo.has_raw {
            return None;
        }
        let read = |kind| self.inner.media.read(kind, &photo.id, Some(photo.file_version)).ok()?;
        let rendering = read(MediaKind::Rendering)?;
        SensorLight::told(media::decode(&read(MediaKind::Light)?, None).ok()?, &rendering).ok()
    }

    /// The light behind a photo as the server has it by now, which makes it when it is first asked. `is_held` tells
    /// whether whoever asks has the [kept](Self::kept_light) one. Blocks; call it from a worker thread.
    #[must_use]
    pub fn light_behind(&self, key: i64, is_held: bool) -> LightBehind {
        self.fetch_light(key, is_held).unwrap_or_else(|error| match error {
            Error::Elea(error) if error.code() == Some(code::NOT_READY) => LightBehind::Making,
            // There is no RAW, or nothing to be made of it now.
            Error::Elea(EleaError::Api { status: 404, .. }) | Error::Decode(_) => LightBehind::Same,
            _ => LightBehind::Unknown,
        })
    }

    fn fetch_light(&self, key: i64, is_held: bool) -> Result<LightBehind> {
        let photo = self.photo_source(key)?;
        let Some(file) = photo.file.as_ref().filter(|_| photo.has_raw && self.starts_from_light()) else {
            return Ok(LightBehind::Same);
        };
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Ok(LightBehind::Same) };
        let (asset, file) = (elea_id(&photo.id)?, elea_id(file)?);
        let told = self.inner.noting(client, self.inner.runtime.block_on(client.sensor_light(asset)))?;
        let rendering = match told {
            Told::Refused { .. } => {
                self.drop_light(&photo)?;
                return Ok(LightBehind::Refused);
            }
            Told::Ready { process, .. } if process != RAW_PROCESS => return Ok(LightBehind::Same),
            Told::Ready { rendering, .. } => serde_json::from_value::<Rendering>(rendering)
                .map_err(|error| Error::Decode(format!("the light behind a photo: {error}")))?,
        };
        if self.kept_rendering(&photo).is_some_and(|kept| kept == rendering) {
            if is_held {
                return Ok(LightBehind::Same);
            }
            if let Some(light) = self.kept_light_of(&photo) {
                return Ok(LightBehind::Ready(light));
            }
        }
        let picture = self.inner.runtime.block_on(client.sensor_light_picture(asset, file));
        let picture = self.inner.noting(client, picture)?;
        let light = SensorLight::new(media::decode(&picture, None)?, rendering.clone());
        self.keep_light(&session, &photo, &picture, &rendering)?;
        Ok(LightBehind::Ready(light))
    }

    /// Whether the server draws edits from the light behind their photos.
    pub(super) fn starts_from_light(&self) -> bool {
        self.editing() >= RAW_SINCE
    }

    fn kept_rendering(&self, photo: &PhotoSource) -> Option<Rendering> {
        let kept = self.inner.media.read(MediaKind::Rendering, &photo.id, Some(photo.file_version)).ok()??;
        serde_json::from_slice(&kept).ok()
    }

    /// The light counts only with its rendering, so the one before goes first and the new one comes last.
    fn keep_light(&self, session: &Session, photo: &PhotoSource, picture: &[u8], rendering: &Rendering) -> Result<()> {
        let rendering = serde_json::to_vec(rendering).map_err(|error| Error::Decode(error.to_string()))?;
        let version = Some(photo.file_version);
        self.inner.media.remove(MediaKind::Rendering, &photo.id, version)?;
        self.inner.keep_media(session, MediaKind::Light, &photo.id, version, picture)?;
        self.inner.keep_media(session, MediaKind::Rendering, &photo.id, version, &rendering)?;
        Ok(())
    }

    fn drop_light(&self, photo: &PhotoSource) -> Result<()> {
        [MediaKind::Rendering, MediaKind::Light]
            .into_iter()
            .try_for_each(|kind| self.inner.media.remove(kind, &photo.id, Some(photo.file_version)))
    }
}
