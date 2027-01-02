//! What makes more of the sky, or of the persons or the subject of a photo, at a touch. The masks it is made of are the
//! core's.

use std::sync::Arc;

use elea_library::masks::full_for_subject;
use elea_library::{
    Editor, ForWhom, FoundPersons, Improved, Improvement, Mask, MaskSubject, Somebody, Stage, SubjectKind, Unsuited,
};

use super::editor::{PhotoEditor, lock};
use super::masking::{MaskLimit, limit_of};
use super::negative::Negative;
use super::persons::{PersonSide, placed};
use crate::{Picture, Problem};

/// What of a photo is improved. Each may have one improvement beside that of the other.
#[uniffi::remote(Enum)]
pub enum Improved {
    Sky,
    Subject,
}

#[uniffi::remote(Enum)]
pub enum Improvement {
    Bluer,
    Dramatic,
    Evening,
    Brighter,
    StandOut,
    GreyAround,
}

/// Why one does not suit a photo.
#[uniffi::remote(Enum)]
pub enum Unsuited {
    White,
    Dark,
    Glowing,
    NoBlue,
    NoClouds,
    OnlyBlue,
    Greenish,
    Alone,
    Colourless,
}

/// What an admin has yet to turn on for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ImprovementLack {
    /// The server finds nothing at all.
    TurnedOff,
    /// It has no model for the sky and for persons.
    NoModel,
}

/// The one a photo has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LaidImprovement {
    pub improvement: Improvement,
    /// 1 to 100.
    pub strength: u8,
    /// The first of its masks.
    pub mask: u32,
}

/// Who of a photo can be improved.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SomebodyState {
    /// Names them for the other functions.
    pub map: String,
    /// Where they are; `None` for all persons together.
    pub side: Option<PersonSide>,
    /// Whether the masks of the photo leave room for them.
    pub is_free: bool,
    pub is_chosen: bool,
}

/// What there is to improve.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Improvable {
    /// Names what it is for the other functions; `None` while that is not known or has no room.
    pub map: Option<String>,
    /// Whether that is a person or all of them.
    pub is_of_persons: bool,
    /// Whether masks that were made by hand are of as much else as they can be.
    pub is_full: bool,
    pub laid: Option<LaidImprovement>,
    /// Those to choose from: all persons together and then each from left to right as the photo lies. Empty without
    /// several.
    pub choices: Vec<SomebodyState>,
}

/// Whether one suits what it would be of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Suit {
    /// So strong to begin with.
    Suits {
        strength: u8,
    },
    Not {
        reason: Unsuited,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ImprovementStart {
    pub improvement: Improvement,
    pub suit: Suit,
}

/// What a photo would be with one, or without.
#[derive(Debug, uniffi::Object)]
pub struct ImprovedStage {
    negative: Arc<Negative>,
    stage: Stage,
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum Improving {
    Stage { stage: Arc<ImprovedStage> },
    Full { limit: MaskLimit },
}

#[uniffi::export]
impl ImprovedStage {
    /// Whether a picture of this one shows the other as well.
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.negative, &other.negative) && self.stage.is_same(&other.stage)
    }
}

/// In the order in which they are offered.
#[uniffi::export]
pub fn improvements_of(improved: Improved) -> Vec<Improvement> {
    improved.improvements().to_vec()
}

#[uniffi::export]
impl PhotoEditor {
    /// What is to be told an admin where nothing can be improved.
    pub fn improvement_lack(&self) -> Option<ImprovementLack> {
        let account = self.library.account()?;
        if !account.draws_sky() {
            None
        } else if account.misses_subjects() {
            Some(ImprovementLack::TurnedOff)
        } else {
            account.misses_sky().then_some(ImprovementLack::NoModel)
        }
    }

    pub fn improvable(&self, improved: Improved) -> Improvable {
        let ForWhom { subject, free, is_full } = self.for_whom(improved);
        let (editor, persons) = (lock(&self.editor), lock(&self.persons));
        let laid = editor.improvement(improved).map(|laid| LaidImprovement {
            improvement: laid.improvement,
            strength: laid.strength,
            mask: laid.masks.first().and_then(|index| u32::try_from(*index).ok()).unwrap_or_default(),
        });
        let choices = match (improved, persons.as_ref()) {
            (Improved::Subject, Some(persons)) if free.len() > 1 => {
                choices_of(persons, &free, subject.as_ref(), &editor)
            }
            _ => Vec::new(),
        };
        Improvable {
            is_of_persons: subject.as_ref().is_some_and(|subject| is_anybody(subject.kind)),
            map: subject.map(|subject| subject.map),
            is_full,
            laid,
            choices,
        }
    }

    /// Has the next improvement be of this one, and that as well which the photo has of somebody else.
    pub fn choose_somebody(&self, map: &str) {
        let Some(subject) = self.improvable_named(map) else { return };
        *lock(&self.held) = Some(subject.clone());
        let mut editor = lock(&self.editor);
        let laid = editor.improvement(Improved::Subject).filter(|laid| laid.subject != subject);
        if let Some(laid) = laid {
            // Without room they could not be chosen.
            let _ = editor.improve(Some((laid.improvement, laid.strength)), &subject, false);
        }
    }

    /// Which of them suit that, by the colours of the photo. `None` where next to nothing of it is there. Takes a while.
    pub fn improvement_starts(&self, map: &str) -> Option<Vec<ImprovementStart>> {
        let subject = self.improvable_named(map)?;
        let room = Arc::clone(&lock(&self.negative).room);
        let start = |(improvement, start): (Improvement, Result<u8, Unsuited>)| ImprovementStart {
            improvement,
            suit: start.map_or_else(|reason| Suit::Not { reason }, |strength| Suit::Suits { strength }),
        };
        Some(room.starts_on(&subject)?.map(start).to_vec())
    }

    /// What the photo would be with so much of one in the place of the one it has of the same, or with none.
    pub fn improving(&self, map: &str, improvement: Option<Improvement>, strength: u8) -> Option<Improving> {
        let subject = self.improvable_named(map)?;
        let negative = Arc::clone(&lock(&self.negative));
        Some(match lock(&self.editor).improved_stage(next(improvement, strength), &subject) {
            Ok(stage) => Improving::Stage { stage: Arc::new(ImprovedStage { negative, stage }) },
            Err(full) => Improving::Full { limit: limit_of(full) },
        })
    }

    /// The middle of the photo in it, as a square of so many pixels. Takes a while.
    pub fn improved_tile(&self, stage: &ImprovedStage, side: u32) -> Result<Picture, Problem> {
        let tile = self.library.stage_tile(self.key, &stage.negative.room, &stage.stage, side);
        let tile = tile.map_err(|error| Problem::of(&error, ""))?;
        Ok(Picture { width: tile.width, height: tile.height, pixels: tile.pixels, version: 0, stands_in: false })
    }

    /// Makes the photo that in a step of its own.
    pub fn improve(&self, map: &str, improvement: Option<Improvement>, strength: u8) {
        if let Some(subject) = self.improvable_named(map) {
            // What there is no room for is offered to nobody.
            let _ = lock(&self.editor).improve(next(improvement, strength), &subject, false);
        }
    }

    /// Sets how strong the one is that the photo has. All until [`Self::let_go`] is one step.
    pub fn set_improvement_strength(&self, improved: Improved, strength: u8) {
        let mut editor = lock(&self.editor);
        if let Some(laid) = editor.improvement(improved) {
            // It has its room already.
            let _ = editor.improve(next(Some(laid.improvement), strength), &laid.subject, true);
        }
    }
}

impl PhotoEditor {
    fn for_whom(&self, improved: Improved) -> ForWhom {
        match improved {
            Improved::Sky => {
                let subject = self.known(SubjectKind::Sky, None);
                let editor = lock(&self.editor);
                let is_full = full_for_subject(editor.masks(), SubjectKind::Sky, None).is_some();
                ForWhom { subject: subject.filter(|_| !is_full), free: Vec::new(), is_full }
            }
            Improved::Subject => {
                let subject = self.known(SubjectKind::Subject, None);
                let (editor, persons, mut held) = (lock(&self.editor), lock(&self.persons), lock(&self.held));
                if let Some(laid) = editor.improvement(Improved::Subject) {
                    *held = Some(laid.subject);
                }
                let persons = persons.as_ref().map(subjects_of);
                editor.for_whom(Somebody {
                    persons: persons.as_deref(),
                    held: held.as_ref(),
                    subject: subject.as_ref(),
                })
            }
        }
    }

    fn improvable_named(&self, map: &str) -> Option<MaskSubject> {
        let (editor, found, persons) = (lock(&self.editor), lock(&self.found), lock(&self.persons));
        let persons = persons.as_ref().map(subjects_of).unwrap_or_default();
        let mut all = Mask::subjects_of(editor.masks()).into_iter().chain(found.iter()).chain(&persons);
        all.find(|subject| subject.map == map).cloned()
    }
}

fn next(improvement: Option<Improvement>, strength: u8) -> Option<(Improvement, u8)> {
    // At 0 nothing would tell any more which one it is.
    improvement.map(|improvement| (improvement, strength.clamp(1, 100)))
}

const fn is_anybody(kind: SubjectKind) -> bool {
    matches!(kind, SubjectKind::Person | SubjectKind::Everyone)
}

/// All persons together first.
fn subjects_of(persons: &FoundPersons) -> Vec<MaskSubject> {
    let all = persons.everyone.iter().chain(persons.persons.iter().map(|person| &person.found));
    all.map(|found| found.subject.clone()).collect()
}

/// `free` is in the order of [`subjects_of`].
fn choices_of(
    persons: &FoundPersons,
    free: &[bool],
    chosen: Option<&MaskSubject>,
    editor: &Editor,
) -> Vec<SomebodyState> {
    let state = |subject: &MaskSubject, side, is_free| SomebodyState {
        map: subject.map.clone(),
        side,
        is_free,
        // The server may have found all of them anew since.
        is_chosen: chosen.is_some_and(|chosen| {
            chosen == subject || [chosen, subject].iter().all(|one| one.kind == SubjectKind::Everyone)
        }),
    };
    let everyone = persons.everyone.iter().zip(free).map(|(all, is_free)| state(&all.subject, None, *is_free));
    let alone = persons.persons.iter().zip(free.iter().skip(usize::from(persons.everyone.is_some())));
    let mut alone: Vec<_> = alone.map(|(person, is_free)| (placed(person, editor), person, *is_free)).collect();
    alone.sort_by(|((one, _), ..), ((other, _), ..)| one.total_cmp(other));
    let alone = alone.into_iter().map(|((_, side), person, is_free)| state(&person.found.subject, Some(side), is_free));
    everyone.chain(alone).collect()
}
