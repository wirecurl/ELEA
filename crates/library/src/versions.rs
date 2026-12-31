//! States of a photo that are kept under names. Elea only. A photo shows one of them everywhere; the others are there to
//! be chosen again.

use elea_editing::{Edits, Image, Picture, Settings, Subjects};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::changes::{EditRequest, NamedStates, Naming, VersionChange};
use crate::edits::{Edited, Source, edited, source_size};
use crate::model::ImageSize;
use crate::store::PhotoVersion;
use crate::{Error, Library, MAX_COMMAND_ASSETS, Result};

/// A version that was dropped.
#[derive(Serialize, Deserialize)]
struct Dropped {
    key: i64,
    name: String,
    edit: Settings,
}

/// What a photo shows, none for its file as it is, and its versions in the order of the server.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhotoStates {
    pub shown: Option<Settings>,
    pub versions: Vec<PhotoVersion>,
}

impl PhotoStates {
    /// Of an edit with its style and of versions as the server sends them; without what is none.
    #[must_use]
    pub fn sent(edit: &str, versions: &str) -> Self {
        let read = |entry: &Value| {
            Settings::with_style(
                entry.get("edit")?.clone(),
                entry.get("style").filter(|style| !style.is_null()).cloned(),
            )
        };
        let shown = serde_json::from_str(edit).ok().and_then(|edit| read(&edit));
        let version = |entry: &Value| {
            let edit = read(entry)?;
            let is_shown = Settings::is_same_state(Some(&edit), shown.as_ref());
            Some(PhotoVersion { name: entry.get("name")?.as_str()?.to_owned(), edit, is_shown })
        };
        let versions = serde_json::from_str::<Vec<Value>>(versions).unwrap_or_default();
        Self { versions: versions.iter().filter_map(version).collect(), shown }
    }

    /// What a state is kept as.
    #[must_use]
    pub fn name_of(&self, state: Option<&Settings>) -> Option<&str> {
        let version = self.versions.iter().find(|version| Settings::is_same_state(Some(&version.edit), state))?;
        Some(&version.name)
    }
}

impl Library {
    /// Whether the server keeps versions, as far as it has said.
    #[must_use]
    pub fn keeps_versions(&self) -> bool {
        self.account().is_some_and(|account| account.keeps_versions())
    }

    pub fn states(&self, key: i64) -> Result<PhotoStates> {
        Ok(PhotoStates { shown: self.shown_state(key)?, versions: self.versions(key)? })
    }

    /// The versions of a photo in the order of the server.
    pub fn versions(&self, key: i64) -> Result<Vec<PhotoVersion>> {
        self.inner.store.versions(key)
    }

    /// What a photo shows; none for its file as it is.
    pub fn shown_state(&self, key: i64) -> Result<Option<Settings>> {
        Ok(self.photo_source(key)?.edits.shown)
    }

    /// Shows a photo in a state it was in, everywhere, or as its file is. Refused with [`Error::LaterEdit`] for one that
    /// only a later version knows.
    pub fn show_state(&self, key: i64, state: Option<&Settings>) -> Result<Edited> {
        if state.is_some_and(|state| !state.is_all_known(Subjects::Unknown)) {
            return Err(Error::LaterEdit);
        }
        if Settings::is_same_state(self.shown_state(key)?.as_ref(), state) {
            return Ok(Edited::default());
        }
        let request = match state {
            Some(_) => EditRequest::Edit {
                steps: Vec::new(),
                knows_perspective: true,
                knows_masks: true,
                knows_spots: true,
                knows_eyes: true,
                knows_light: true,
            },
            None => EditRequest::Reset,
        };
        let next = |_: Option<&Settings>, _: bool| (state.cloned(), request.clone());
        self.keep_decision(|| edited(&self.inner.store.enqueue_edits(&[key], MAX_COMMAND_ASSETS, next)?))
    }

    /// Keeps a state the photo has or had under a name, which goes from any other state. Whether that changes anything.
    /// The original is refused, as it is always there.
    pub fn keep_version(&self, key: i64, name: &str, state: Option<Settings>) -> Result<bool> {
        let ask = |states: &NamedStates| states.keeping(name, state);
        Ok(self.name(key, ask)?.is_some())
    }

    /// Whether that changes anything.
    pub fn rename_version(&self, key: i64, from: &str, to: &str) -> Result<bool> {
        Ok(self.name(key, |states| states.renaming(from, to))?.is_some())
    }

    /// Takes the name of a version away; its state stays in the history. Returns what [`Self::restore_version`] takes,
    /// unless there was none.
    pub fn drop_version(&self, key: i64, name: &str) -> Result<Option<String>> {
        let mut dropped = None;
        let ask = |states: &NamedStates| {
            dropped = states.versions().find(|(other, _)| *other == name).map(|(_, edit)| edit.clone());
            Ok(dropped.is_some().then(|| Naming::Drop { name: name.to_owned(), of: None }))
        };
        self.name(key, ask)?;
        let undo = |edit| serde_json::to_string(&Dropped { key, name: name.to_owned(), edit });
        Ok(dropped.map(undo).transpose().map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?)
    }

    /// Keeps a version again that was dropped. Whether that changes anything.
    pub fn restore_version(&self, undo: &str) -> Result<bool> {
        // Made by this library a moment ago, so one it cannot read is none.
        let Dropped { key, name, edit } = serde_json::from_str(undo).map_err(|_| Error::Unsupported)?;
        self.keep_version(key, &name, Some(edit))
    }

    fn name(
        &self,
        key: i64,
        ask: impl FnOnce(&NamedStates) -> Result<Option<Naming>>,
    ) -> Result<Option<VersionChange>> {
        if !self.keeps_versions() {
            return Err(Error::Unsupported);
        }
        self.keep_decision(|| self.inner.store.enqueue_naming(key, ask))
    }

    /// The photo in a state it was in, or as its file is, as large as [`Library::image`] has it for `size`. Refused with
    /// [`Error::LaterEdit`] for one that only a later version can draw. Blocks; call it from a worker thread.
    pub fn picture_in(&self, key: i64, state: Option<&Settings>, size: ImageSize) -> Result<Image> {
        let photo = self.photo_source(key)?;
        let edits = Edits { shown: state.cloned(), ..photo.edits.clone() };
        let picture = edits.picture();
        if let Picture::Made(settings) = &picture {
            if !settings.is_all_known(photo.edits.subjects) {
                return Err(Error::LaterEdit);
            }
            // Drawing goes on without a table, which the picture would lack.
            if let Some(table) = settings.adjustments().look.and_then(|look| look.lut) {
                self.have_table(&table)?;
            }
        }
        self.drawn_from(Source::Anywhere, &photo, &picture, source_size(&picture, size), size)
    }
}
