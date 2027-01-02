//! Having the server look for the subject of a photo, for its sky or for its persons, to make masks of.

use elea_library::{Error, ErrorKind, Mask, MaskSubject, PersonsAnswer, SubjectAnswer, masks};
use elea_protocol::SubjectKind;

use super::editor::{PhotoEditor, lock};
use super::masking::{MaskLimit, NewMask, limit_of};

/// What the server finds in a photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Sought {
    Subject,
    Sky,
    /// One of several, who is to be chosen of [`PhotoEditor::persons`] then.
    Person,
}

impl From<Sought> for SubjectKind {
    fn from(sought: Sought) -> Self {
        match sought {
            Sought::Subject => Self::Subject,
            Sought::Sky => Self::Sky,
            Sought::Person => Self::Person,
        }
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
    /// Nothing in the photo stands out from the rest, or it has no sky or nobody in it.
    NothingClear,
    /// There is one person only, whom the subject is as well.
    Alone,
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
            // Of whom there are masks already says nothing of the others.
            Sought::Person => (false, account.finds_persons(), account.misses_persons()),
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
        match sought {
            Sought::Subject | Sought::Sky => self.known(sought.into(), index).is_some(),
            Sought::Person => self.count_persons().is_some_and(|count| count > 1),
        }
    }

    /// What is in the way of such a mask or shape, beside how many of them there are.
    pub fn limit_for(&self, sought: Sought, index: Option<u32>) -> Option<MaskLimit> {
        let editor = lock(&self.editor);
        let mask = index.and_then(|index| editor.masks().get(index as usize));
        // Of several persons only the one it is of already would be left to choose.
        if sought == Sought::Person && mask.and_then(Mask::subject).is_some() {
            return Some(MaskLimit::OtherSubject);
        }
        masks::full_for_subject(editor.masks(), sought.into(), mask).map(limit_of)
    }

    /// Has the server look for it, which may take minutes. Blocks.
    pub fn find(&self, sought: Sought, search: &SubjectSearch) -> Finding {
        let finding = match sought {
            Sought::Subject => self.find_one(elea_library::Sought::Subject, search),
            Sought::Sky => self.find_one(elea_library::Sought::Sky, search),
            Sought::Person => self.find_persons(search),
        };
        finding.unwrap_or_else(|error| Finding::Failed { problem: error.kind().into() })
    }
}

impl PhotoEditor {
    fn find_one(&self, sought: elea_library::Sought, search: &SubjectSearch) -> Result<Finding, Error> {
        Ok(match self.library.find_subject(self.key, sought, &search.0)? {
            SubjectAnswer::Found(found) => {
                self.learn(&found);
                Finding::Found
            }
            SubjectAnswer::NothingClear => Finding::NothingClear,
            SubjectAnswer::Stopped => Finding::Stopped,
        })
    }

    fn find_persons(&self, search: &SubjectSearch) -> Result<Finding, Error> {
        if self.count_persons().is_none() {
            match self.library.find_persons(self.key, &search.0)? {
                PersonsAnswer::Found(found) => self.meet(found),
                PersonsAnswer::Stopped => return Ok(Finding::Stopped),
            }
        }
        Ok(match self.count_persons() {
            None | Some(0) => Finding::NothingClear,
            Some(1) => Finding::Alone,
            Some(_) => Finding::Found,
        })
    }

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
            NewMask::Person { map } => Some(masks::new_subject(self.somebody(&map)?, false)),
            NewMask::AroundPerson { map } => Some(masks::new_subject(self.somebody(&map)?, true)),
        }
    }
}
