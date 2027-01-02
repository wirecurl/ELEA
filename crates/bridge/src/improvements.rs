//! Improvements of the sky, or of the persons or the subject of a photo, in the editor.

use elea_library::{ForWhom, Improved, Improvement, MaskSubject, Somebody, SubjectKind, Unsuited};

use crate::masks::subject_kind;
use crate::persons::FoundPersons;
use crate::{Darkroom, Editor, Stage, ffi, original_stage};

pub struct Improvable(pub(crate) Option<MaskSubject>);

impl From<ffi::Improved> for Improved {
    fn from(improved: ffi::Improved) -> Self {
        match improved {
            ffi::Improved::Sky => Self::Sky,
            _ => Self::Subject,
        }
    }
}

impl From<Improvement> for ffi::Improvement {
    fn from(improvement: Improvement) -> Self {
        match improvement {
            Improvement::Bluer => Self::Bluer,
            Improvement::Dramatic => Self::Dramatic,
            Improvement::Evening => Self::Evening,
            Improvement::Brighter => Self::Brighter,
            Improvement::StandOut => Self::StandOut,
            Improvement::GreyAround => Self::GreyAround,
        }
    }
}

fn improvement_of(improvement: ffi::Improvement) -> Improvement {
    match improvement {
        ffi::Improvement::Dramatic => Improvement::Dramatic,
        ffi::Improvement::Evening => Improvement::Evening,
        ffi::Improvement::Brighter => Improvement::Brighter,
        ffi::Improvement::StandOut => Improvement::StandOut,
        ffi::Improvement::GreyAround => Improvement::GreyAround,
        _ => Improvement::Bluer,
    }
}

impl From<Unsuited> for ffi::Unsuited {
    fn from(unsuited: Unsuited) -> Self {
        match unsuited {
            Unsuited::White => Self::White,
            Unsuited::Dark => Self::Dark,
            Unsuited::Glowing => Self::Glowing,
            Unsuited::NoBlue => Self::NoBlue,
            Unsuited::NoClouds => Self::NoClouds,
            Unsuited::OnlyBlue => Self::OnlyBlue,
            Unsuited::Greenish => Self::Greenish,
            Unsuited::Alone => Self::Alone,
            Unsuited::Colourless => Self::Colourless,
        }
    }
}

/// None for a strength of 0.
fn next(improvement: ffi::Improvement, strength: u32) -> Option<(Improvement, u8)> {
    let strength = u8::try_from(strength.min(100)).unwrap_or_default();
    (strength > 0).then(|| (improvement_of(improvement), strength))
}

pub(crate) fn improvements_of(improved: ffi::Improved) -> Vec<ffi::Improvement> {
    Improved::from(improved).improvements().map(ffi::Improvement::from).to_vec()
}

pub(crate) fn no_improvable() -> Box<Improvable> {
    Box::new(Improvable(None))
}

impl Improvable {
    pub(crate) fn is_any(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        self.0 == other.0
    }

    pub(crate) fn is_of_persons(&self) -> bool {
        let is_any = |kind| matches!(kind, SubjectKind::Person | SubjectKind::Everyone);
        self.0.as_ref().is_some_and(|subject| is_any(subject.kind))
    }

    pub(crate) fn is_everyone(&self) -> bool {
        self.0.as_ref().is_some_and(|subject| subject.kind == SubjectKind::Everyone)
    }
}

impl Darkroom {
    pub(crate) fn starts_on(&self, subject: &Improvable) -> Vec<ffi::ImprovementStart> {
        let starts = subject.0.as_ref().and_then(|subject| self.0.starts_on(subject));
        let start = |(improvement, start): (Improvement, Result<u8, Unsuited>)| ffi::ImprovementStart {
            improvement: improvement.into(),
            strength: start.map_or(0, u32::from),
            unsuited: start.err().map_or(ffi::Unsuited::Nothing, ffi::Unsuited::from),
        };
        starts.into_iter().flatten().map(start).collect()
    }
}

impl Editor {
    pub(crate) fn improvable(&self, kind: ffi::SubjectKind) -> Box<Improvable> {
        Box::new(Improvable(self.subject(subject_kind(kind), None).cloned()))
    }

    pub(crate) fn for_whom(&self, persons: &FoundPersons, is_known: bool, held: &Improvable) -> ffi::ForWhom {
        let all = persons.subjects();
        let somebody = Somebody {
            persons: is_known.then_some(&all),
            held: held.0.as_ref(),
            subject: self.subject(SubjectKind::Subject, None),
        };
        let ForWhom { subject, free, is_full } = self.0.for_whom(somebody);
        ffi::ForWhom { subject: Box::new(Improvable(subject)), free, is_full }
    }

    pub(crate) fn improvement(&self, improved: ffi::Improved) -> ffi::LaidImprovement {
        match self.0.improvement(improved.into()) {
            Some(laid) => ffi::LaidImprovement {
                improvement: laid.improvement.into(),
                strength: laid.strength.into(),
                mask: laid.masks.first().and_then(|index| u32::try_from(*index).ok()).unwrap_or_default(),
                subject: Box::new(Improvable(Some(laid.subject))),
            },
            None => ffi::LaidImprovement {
                improvement: ffi::Improvement::Bluer,
                strength: 0,
                mask: 0,
                subject: Box::new(Improvable(None)),
            },
        }
    }

    pub(crate) fn improve(
        &mut self,
        subject: &Improvable,
        improvement: ffi::Improvement,
        strength: u32,
        held: bool,
    ) -> ffi::MaskFull {
        let Some(subject) = &subject.0 else { return ffi::MaskFull::Nothing };
        self.0.improve(next(improvement, strength), subject, held).err().into()
    }

    pub(crate) fn improved(
        &self,
        subject: &Improvable,
        improvement: ffi::Improvement,
        strength: u32,
    ) -> ffi::ImprovedStage {
        let made =
            subject.0.as_ref().map(|subject| self.0.improved_stage(next(improvement, strength), subject)).transpose();
        let full = made.as_ref().err().copied().into();
        ffi::ImprovedStage {
            full,
            stage: made.ok().flatten().map_or_else(original_stage, |stage| Box::new(Stage(stage))),
        }
    }
}
