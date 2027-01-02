use elea_library::{EditStyle, Settings, Subjects, VersionNames};

use crate::{Editor, History, Library, at, ffi, image, image_size, named, outcome, photos_edited};

pub struct PhotoStates(elea_library::PhotoStates);

pub struct PhotoState(Option<Settings>);

pub fn photo_states_of(edit: &str, versions: &str) -> Box<PhotoStates> {
    Box::new(PhotoStates(elea_library::PhotoStates::sent(edit, versions)))
}

/// As `elea_library::CopyWish::versions`.
pub struct CopiedVersions(pub(crate) Vec<Option<Settings>>);

pub fn new_copied_versions() -> Box<CopiedVersions> {
    Box::new(CopiedVersions(Vec::new()))
}

impl CopiedVersions {
    pub(crate) fn add(&mut self, state: &PhotoState) {
        self.0.push(state.0.clone());
    }
}

pub fn original_state() -> Box<PhotoState> {
    Box::new(PhotoState(None))
}

/// What is called a preset, an imported look or a built-in one.
pub fn style_name(style: Option<&EditStyle>) -> ffi::StyleName {
    let look = style.and_then(|style| style.adjustments.look.as_ref());
    let imported = look.filter(|look| look.lut.is_some()).map(|look| look.name.as_str());
    ffi::StyleName {
        is_any: style.is_some(),
        name: style.and_then(|style| style.name.as_deref()).or(imported).unwrap_or_default().to_owned(),
        look: look.filter(|look| look.lut.is_none()).map(|look| look.name.clone()).unwrap_or_default(),
        is_correction: style.is_some_and(|style| style.adjustments.is_neutral()),
    }
}

impl PhotoStates {
    pub(crate) fn versions(&self) -> Vec<ffi::KeptVersion> {
        self.0
            .versions
            .iter()
            .map(|version| ffi::KeptVersion { name: version.name.clone(), is_shown: version.is_shown })
            .collect()
    }

    pub(crate) fn version(&self, index: u32) -> Box<PhotoState> {
        Box::new(PhotoState(self.0.versions.get(at(index)).map(|version| version.edit.clone())))
    }

    pub(crate) fn shown(&self) -> Box<PhotoState> {
        Box::new(PhotoState(self.0.shown.clone()))
    }

    pub(crate) fn name_of(&self, state: &PhotoState) -> String {
        self.0.name_of(state.0.as_ref()).unwrap_or_default().to_owned()
    }
}

impl PhotoState {
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Settings::is_same_state(self.0.as_ref(), other.0.as_ref())
    }

    pub(crate) fn is_original(&self) -> bool {
        Settings::is_same_state(self.0.as_ref(), None)
    }

    pub(crate) fn is_known(&self) -> bool {
        self.0.as_ref().is_none_or(|edit| edit.is_all_known(Subjects::NoPersons))
    }

    pub(crate) fn style(&self) -> ffi::StyleName {
        style_name(self.0.as_ref().and_then(Settings::style).as_ref())
    }
}

impl History {
    pub(crate) fn state_of(&self, version: u32) -> Box<PhotoState> {
        Box::new(PhotoState(self.0.get(at(version)).and_then(|version| version.stage.settings(None))))
    }
}

impl Editor {
    pub(crate) fn state_to_save(&self, states: &PhotoStates) -> Box<PhotoState> {
        Box::new(PhotoState(self.0.result(states.0.shown.as_ref()).0))
    }
}

impl Library {
    pub(crate) fn photo_states(&self, key: i64) -> elea_library::Result<Box<PhotoStates>> {
        Ok(Box::new(PhotoStates(self.0.states(key)?)))
    }

    pub(crate) fn show_state(&self, key: i64, state: &PhotoState) -> ffi::PhotosEdited {
        photos_edited(self.0.show_state(key, state.0.as_ref()))
    }

    pub(crate) fn keep_version(&self, key: i64, name: &str, state: &PhotoState) -> ffi::Outcome {
        outcome(self.0.keep_version(key, name, state.0.clone()).map(|_| ()))
    }

    pub(crate) fn rename_version(&self, key: i64, from: &str, to: &str) -> ffi::Outcome {
        outcome(self.0.rename_version(key, from, to).map(|_| ()))
    }

    pub(crate) fn drop_version(&self, key: i64, name: &str) -> ffi::VersionDropped {
        let mut undo = None;
        let dropped = self.0.drop_version(key, name).map(|dropped| undo = dropped);
        ffi::VersionDropped { outcome: outcome(dropped), undo: undo.unwrap_or_default() }
    }

    pub(crate) fn restore_version(&self, undo: &str) -> ffi::Outcome {
        outcome(self.0.restore_version(undo).map(|_| ()))
    }

    pub(crate) fn picture_in(
        &self,
        key: i64,
        state: &PhotoState,
        size: ffi::ImageSize,
    ) -> elea_library::Result<ffi::Image> {
        Ok(image(self.0.picture_in(key, state.0.as_ref(), image_size(size))?))
    }

    pub(crate) fn save_version(&self, key: i64, editor: &Editor, name: &str, earlier: &str) -> ffi::PhotosEdited {
        let names = VersionNames { name: name.to_owned(), earlier: named(earlier).map(str::to_owned) };
        photos_edited(self.0.save_edit(key, &editor.0, Some(&names)))
    }
}
