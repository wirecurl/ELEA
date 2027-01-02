//! The subject of a photo, its sky and its persons: having the server look for the first two, and the maps of where they
//! are, without which no mask of them is drawn.

use std::time::Duration;

use elea_color::{Subject, SubjectMap};
use elea_editing::{Darkroom, Image, draw};
use elea_protocol::{Mask, MaskSubject, SubjectKind};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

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

/// Where a subject, the sky or a person is in its photo, for the rooms of that.
#[derive(Debug, Clone)]
pub struct FoundSubject {
    pub subject: MaskSubject,
    pub(super) place: Subject,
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
    pub(super) fn in_picture(&self, picture: &Image) -> SubjectMap {
        draw::subject_map(picture, &self.place)
    }
}

/// What the server finds at most one of in a photo. Persons are told apart with [`Library::find_persons`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sought {
    Subject,
    Sky,
}

impl From<Sought> for SubjectKind {
    fn from(sought: Sought) -> Self {
        match sought {
            Sought::Subject => Self::Subject,
            Sought::Sky => Self::Sky,
        }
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

/// The way for another thread to end [`Library::find_subject`] or [`Library::find_persons`], also before it has begun.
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
    /// Has the server look for the subject of a photo or its sky, which may take it minutes, and keeps the map of it. Refused
    /// with [`Error::Unsupported`] on Immich. Where the server turns out not to find such any more, it is asked again what
    /// it does. Blocks; call it from a worker thread.
    pub fn find_subject(&self, key: i64, sought: Sought, search: &SubjectSearch) -> Result<SubjectAnswer> {
        self.unless_gone(self.look_for(key, sought, search))
    }

    /// Asks the server what it does where an answer is that it does not find such any more.
    pub(super) fn unless_gone<T>(&self, answer: Result<T>) -> Result<T> {
        let is_gone = |error: &Error| matches!(error.kind(), ErrorKind::SubjectsDisabled | ErrorKind::SubjectsNotReady);
        if answer.as_ref().is_err_and(is_gone) {
            self.refresh();
        }
        answer
    }

    fn look_for(&self, key: i64, sought: Sought, search: &SubjectSearch) -> Result<SubjectAnswer> {
        let photo = self.photo_source(key)?;
        let session = self.live_session()?;
        let asset = elea_id(&photo.id)?;
        let answer = self.ask(&session, search, async |client| client.find_subject(asset, sought).await)?;
        let Some(map) = answer else { return Ok(SubjectAnswer::Stopped) };
        let Some(map) = map else { return Ok(SubjectAnswer::NothingClear) };
        let found = self.found(&session, &photo, MaskSubject { map, kind: sought.into() }, search)?;
        Ok(found.map_or(SubjectAnswer::Stopped, SubjectAnswer::Found))
    }

    /// What the server answers to a question that may take it minutes; `None` once the search is stopped.
    pub(super) fn ask<T>(
        &self,
        session: &Session,
        search: &SubjectSearch,
        question: impl AsyncFn(&Client) -> std::result::Result<T, EleaError>,
    ) -> Result<Option<T>> {
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let asked = search.unless_stopped(async { tokio::time::timeout(SEARCH, asked(client, question)).await });
        match self.inner.runtime.block_on(asked) {
            None => Ok(None),
            Some(Err(_)) => Err(Error::SubjectTookTooLong),
            Some(Ok(answer)) => self.inner.noting(client, answer).map(Some),
        }
    }

    /// Something the server found with its map, which is kept then; `None` once the search is stopped.
    pub(super) fn found(
        &self,
        session: &Session,
        photo: &PhotoSource,
        subject: MaskSubject,
        search: &SubjectSearch,
    ) -> Result<Option<FoundSubject>> {
        let kept = self.kept_subject(photo, &subject.map)?;
        let place = if kept.is_some() {
            kept
        } else {
            let fetched = self.fetched(session, photo, &subject.map);
            self.inner.runtime.block_on(search.unless_stopped(fetched)).transpose()?
        };
        Ok(place.map(|place| FoundSubject::new(subject, place)))
    }

    /// Lets the masks of a photo be drawn in a room of it. Refused with [`Error::SubjectNotKept`] where a map of theirs is
    /// neither here nor to be had now. Blocks; call it from a worker thread.
    pub fn learn_subject(&self, key: i64, room: &Darkroom, masks: &[Mask]) -> Result<()> {
        for subject in Mask::subjects_of(masks) {
            if !room.knows_subject(&subject.map) {
                self.place_of(Source::Anywhere, &self.photo_source(key)?, subject).map_err(missing)?.teach(room);
            }
        }
        Ok(())
    }

    /// What the masks of a photo are of, all of it or none.
    pub(super) fn subjects_in(&self, source: Source, photo: &PhotoSource, masks: &[Mask]) -> Result<Vec<FoundSubject>> {
        Mask::subjects_of(masks).into_iter().map(|subject| self.place_of(source, photo, subject)).collect()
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

async fn asked<T>(
    client: &Client,
    question: impl AsyncFn(&Client) -> std::result::Result<T, EleaError>,
) -> std::result::Result<T, EleaError> {
    let patient = client.patient()?;
    for wait in WAITS {
        match question(&patient).await {
            Err(error) if error.code() == Some(code::NOT_READY) => tokio::time::sleep(wait).await,
            answer => return answer,
        }
    }
    question(&patient).await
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
