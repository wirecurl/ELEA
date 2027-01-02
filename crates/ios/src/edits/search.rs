//! Having the server look for the subject of a photo or for its sky, to make masks of.

use elea_library::{ErrorKind, Mask, MaskSubject, SubjectAnswer, masks};
use elea_protocol::SubjectKind;

use super::editor::{PhotoEditor, lock};
use super::masking::{MaskLimit, NewMask, limit_of};

/// What the server finds at most one of in a photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Sought {
    Subject,
    Sky,
}

impl From<Sought> for elea_library::Sought {
    fn from(sought: Sought) -> Self {
        match sought {
            Sought::Subject => Self::Subject,
            Sought::Sky => Self::Sky,
        }
    }
}

impl From<Sought> for SubjectKind {
    fn from(sought: Sought) -> Self {
        elea_library::Sought::from(sought).into()
    }
}

/// Whether masks can be made of something the server finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Offer {
    Ready,
    /// Not yet, but the user looks after the server and can turn it on.
    TurnedOff,
    None,
}

/// The way for another thread to end [`PhotoEditor::find`], also before it has begun.
#[derive(Debug, Default, uniffi::Object)]
pub struct SubjectSearch(elea_library::SubjectSearch);

#[uniffi::export]
impl SubjectSearch {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }

    /// The server may go on, but nobody waits for it any more.
    pub fn stop(&self) {
        self.0.stop();
    }
}

/// What came of [`PhotoEditor::find`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Finding {
    /// From now on there can be masks of it.
    Found,
    /// Nothing in the photo stands out from the rest, or it has no sky.
    NothingClear,
    Stopped,
    Failed {
        problem: SearchProblem,
    },
}

/// Why the server did not look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SearchProblem {
    TurnedOff,
    /// It does not have the model for it yet.
    NoModel,
    /// Too many photos wait for it.
    Busy,
    NoMemory,
    OriginalsAway,
    Offline,
    Failed,
}

impl From<ErrorKind> for SearchProblem {
    fn from(kind: ErrorKind) -> Self {
        match kind {
            ErrorKind::SubjectsDisabled => Self::TurnedOff,
            ErrorKind::SubjectsNotReady => Self::NoModel,
            ErrorKind::TooManySubjects => Self::Busy,
            ErrorKind::ServerMemoryLow => Self::NoMemory,
            ErrorKind::OriginalsAway => Self::OriginalsAway,
            ErrorKind::Offline => Self::Offline,
            _ => Self::Failed,
        }
    }
}

#[uniffi::export]
impl PhotoEditor {
    pub fn offer(&self, sought: Sought) -> Offer {
        let Some(account) = self.library.account() else { return Offer::None };
        let (draws, finds, misses) = match sought {
            Sought::Subject => (account.draws_subjects(), account.finds_subjects(), account.misses_subjects()),
            Sought::Sky => (account.draws_sky(), account.finds_sky(), account.misses_sky()),
        };
        if finds || (draws && self.knows(sought, None)) {
            Offer::Ready
        } else if misses {
            Offer::TurnedOff
        } else {
            Offer::None
        }
    }

    /// Whether it is found already for a further mask, or for a further shape of the mask at `index`.
    pub fn knows(&self, sought: Sought, index: Option<u32>) -> bool {
        self.known(sought.into(), index).is_some()
    }

    /// What is in the way of such a mask or shape, beside how many of them there are.
    pub fn limit_for(&self, sought: Sought, index: Option<u32>) -> Option<MaskLimit> {
        let editor = lock(&self.editor);
        let mask = index.and_then(|index| editor.masks().get(index as usize));
        masks::full_for_subject(editor.masks(), sought.into(), mask).map(limit_of)
    }

    /// Has the server look for it, which may take minutes. Blocks.
    pub fn find(&self, sought: Sought, search: &SubjectSearch) -> Finding {
        let found = match self.library.find_subject(self.key, sought.into(), &search.0) {
            Ok(SubjectAnswer::Found(found)) => found,
            Ok(SubjectAnswer::NothingClear) => return Finding::NothingClear,
            Ok(SubjectAnswer::Stopped) => return Finding::Stopped,
            Err(error) => return Finding::Failed { problem: error.kind().into() },
        };
        self.learn(&found);
        Finding::Found
    }
}

impl PhotoEditor {
    /// Before all else what the mask at `index` is of already: it takes no other.
    pub(super) fn known(&self, kind: SubjectKind, index: Option<u32>) -> Option<MaskSubject> {
        let editor = lock(&self.editor);
        let own = index.and_then(|index| editor.masks().get(index as usize)?.subject());
        let found = lock(&self.found);
        let mut all = own.into_iter().chain(Mask::subjects_of(editor.masks())).chain(found.iter());
        all.find(|subject| subject.kind == kind).cloned()
    }

    /// As a mask of its own, or for the mask at `index`; `None` for what is not found.
    pub(super) fn made(&self, new: NewMask, index: Option<u32>) -> Option<Mask> {
        let of = |kind, is_around| Some(masks::new_subject(self.known(kind, index)?, is_around));
        let shown = || {
            let editor = lock(&self.editor);
            (editor.geometry(), editor.size())
        };
        match new {
            NewMask::Gradient => Some(shown()).map(|(edit, size)| masks::new_gradient(&edit, size)),
            NewMask::Circle => Some(shown()).map(|(edit, size)| masks::new_circle(&edit, size)),
            NewMask::Subject => of(SubjectKind::Subject, false),
            NewMask::Background => of(SubjectKind::Subject, true),
            NewMask::Sky => of(SubjectKind::Sky, false),
            NewMask::AroundSky => of(SubjectKind::Sky, true),
        }
    }
}
