//! The subject of a photo and its sky: having the server look for them, and the maps of where they are, without which no
//! mask of them is drawn.

use std::time::Duration;

use elea_color::{Subject, SubjectMap};
use elea_editing::{Darkroom, Image, draw};
use elea_protocol::{Mask, MaskSubject, SubjectKind};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use uuid::Uuid;

use super::Source;
use crate::elea::{Client, Error as EleaError, code};
use crate::media::MediaKind;
use crate::store::PhotoSource;
use crate::{Backend, Error, ErrorKind, Library, Result, Session, elea_id};

/// The longest a search takes. The server gives up before that.
const SEARCH: Duration = Duration::from_secs(200);

/// How long to wait before the server is asked again for a photo it has no picture of yet.
const WAITS: [Duration; 4] =
    [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8)];

/// Where a subject is in its photo, for the rooms of that.
#[derive(Debug, Clone)]
pub struct FoundSubject {
    pub subject: MaskSubject,
    place: Subject,
}

impl FoundSubject {
    #[must_use]
    pub fn new(subject: MaskSubject, place: Subject) -> Self {
        Self { subject, place }
    }

    pub fn teach(&self, room: &Darkroom) {
        room.learn_subject(&self.subject.map, self.place.clone());
    }

    /// In the picture of the whole photo that masks are laid on.
    pub(super) fn in_picture(self, picture: &Image) -> SubjectMap {
        draw::subject_map(picture, &self.place)
    }
}

/// What came of [`Library::find_subject`].
#[derive(Debug)]
pub enum SubjectAnswer {
    Found(FoundSubject),
    /// Nothing in the photo stands out from the rest, or it has no sky.
    NothingClear,
    Stopped,
}

/// The way for another thread to end [`Library::find_subject`], also before it has begun.
#[derive(Debug, Default)]
pub struct SubjectSearch(watch::Sender<bool>);

impl SubjectSearch {
    /// The server may go on, but nobody waits for it any more.
    pub fn stop(&self) {
        self.0.send_replace(true);
    }

    /// `None` once it is stopped.
    async fn unless_stopped<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let mut stopped = self.0.subscribe();
        tokio::select! {
            biased;
            _ = stopped.wait_for(|is_stopped| *is_stopped) => None,
            done = work => Some(done),
        }
    }
}

impl Library {
    /// Has the server look for what is of this `kind` in a photo, which may take it minutes, and keeps the map of it. Refused
    /// with [`Error::Unsupported`] on Immich. Where the server turns out not to find such any more, it is asked again what
    /// it does. Blocks; call it from a worker thread.
    pub fn find_subject(&self, key: i64, kind: SubjectKind, search: &SubjectSearch) -> Result<SubjectAnswer> {
        let answer = self.look_for(key, kind, search);
        let is_gone = |error: &Error| matches!(error.kind(), ErrorKind::SubjectsDisabled | ErrorKind::SubjectsNotReady);
        if answer.as_ref().is_err_and(is_gone) {
            self.refresh();
        }
        answer
    }

    fn look_for(&self, key: i64, kind: SubjectKind, search: &SubjectSearch) -> Result<SubjectAnswer> {
        let photo = self.photo_source(key)?;
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let asset = elea_id(&photo.id)?;
        let asked = search.unless_stopped(async { tokio::time::timeout(SEARCH, asked(client, asset, kind)).await });
        let map = match self.inner.runtime.block_on(asked) {
            None => return Ok(SubjectAnswer::Stopped),
            Some(Err(_)) => return Err(Error::SubjectTookTooLong),
            Some(Ok(answer)) => self.inner.noting(client, answer)?,
        };
        let Some(map) = map else { return Ok(SubjectAnswer::NothingClear) };
        let place = match self.kept_subject(&photo, &map)? {
            Some(place) => place,
            None => match self.inner.runtime.block_on(search.unless_stopped(self.fetched(&session, &photo, &map))) {
                None => return Ok(SubjectAnswer::Stopped),
                Some(place) => place?,
            },
        };
        Ok(SubjectAnswer::Found(FoundSubject::new(MaskSubject { map, kind }, place)))
    }

    /// Lets the masks of a photo be drawn in a room of it. Refused with [`Error::SubjectNotKept`] where the map is neither here
    /// nor to be had now. Blocks; call it from a worker thread.
    pub fn learn_subject(&self, key: i64, room: &Darkroom, masks: &[Mask]) -> Result<()> {
        for subject in Mask::subjects_of(masks) {
            if !room.knows_subject(&subject.map) {
                self.place_of(Source::Anywhere, &self.photo_source(key)?, subject).map_err(missing)?.teach(room);
            }
        }
        Ok(())
    }

    /// The subject some masks of a photo are of, if any is. An edit with more than one is not drawn here.
    pub(super) fn subject_in(
        &self,
        source: Source,
        photo: &PhotoSource,
        masks: &[Mask],
    ) -> Result<Option<FoundSubject>> {
        Mask::subjects_of(masks).first().map(|subject| self.place_of(source, photo, subject)).transpose()
    }

    fn place_of(&self, source: Source, photo: &PhotoSource, subject: &MaskSubject) -> Result<FoundSubject> {
        let place = match (self.kept_subject(photo, &subject.map)?, source) {
            (Some(place), _) => place,
            (None, Source::Cache) => return Err(Error::NotKept),
            (None, Source::Anywhere) => {
                let session = self.live_session()?;
                self.inner.runtime.block_on(self.fetched(&session, photo, &subject.map))?
            }
        };
        Ok(FoundSubject::new(subject.clone(), place))
    }

    fn kept_subject(&self, photo: &PhotoSource, map: &str) -> Result<Option<Subject>> {
        let kept = self.inner.media.read(MediaKind::Subject, &photo.id, Some(version_of(map)?))?;
        // One that was damaged on the disk is fetched again.
        Ok(kept.and_then(|bytes| subject_of(&bytes, map).ok()))
    }

    async fn fetched(&self, session: &Session, photo: &PhotoSource, map: &str) -> Result<Subject> {
        let version = version_of(map)?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let bytes = self.inner.noting(client, client.subject_map(elea_id(&photo.id)?, map).await)?;
        let subject = subject_of(&bytes, map)?;
        self.inner.keep_media(session, MediaKind::Subject, &photo.id, Some(version), &bytes)?;
        Ok(subject)
    }
}

/// The name of the map that the server found.
async fn asked(client: &Client, asset: Uuid, kind: SubjectKind) -> std::result::Result<Option<String>, EleaError> {
    let patient = client.patient()?;
    for wait in WAITS {
        match patient.find_subject(asset, kind).await {
            Err(error) if error.code() == Some(code::NOT_READY) => tokio::time::sleep(wait).await,
            answer => return answer,
        }
    }
    patient.find_subject(asset, kind).await
}

/// Tells the maps of a photo apart, which are named by their SHA-256.
fn version_of(map: &str) -> Result<u32> {
    let is_name = map.len() == 64 && map.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    let version = map.get(..8).filter(|_| is_name).and_then(|start| u32::from_str_radix(start, 16).ok());
    version.ok_or_else(|| EleaError::Malformed("a subject without a map".to_owned()).into())
}

fn subject_of(bytes: &[u8], map: &str) -> Result<Subject> {
    let sha256 = Sha256::digest(bytes).iter().fold(String::new(), |hex, byte| format!("{hex}{byte:02x}"));
    let cells = (sha256 == map).then(|| image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok());
    let cells = cells.flatten().map(image::DynamicImage::into_luma8);
    cells
        .and_then(|cells| Subject::new(cells.dimensions(), cells.into_raw()))
        .ok_or_else(|| Error::Decode("not the map of a subject".to_owned()))
}

/// Why a photo cannot be edited without the map of its subject.
pub(super) fn missing(error: Error) -> Error {
    match error.kind() {
        ErrorKind::Offline | ErrorKind::Tls | ErrorKind::SignedOut => Error::SubjectNotKept,
        _ if matches!(error, Error::SignedOut) => Error::SubjectNotKept,
        _ => error,
    }
}
