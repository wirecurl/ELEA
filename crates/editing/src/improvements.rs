//! Improvements of the sky, or of the persons or the subject of a photo, at a touch. Each is a recipe of masks of that,
//! as strong as wanted, and nothing else: an edit does not say that it has one. It is told by its masks, which have
//! exactly the values of a recipe at some strength. So every client draws it as any other edit, and once somebody
//! changes one of its masks they are masks like all others.
//!
//! The web app follows this; `improvement-cases.json` beside this crate's manifest holds examples to test it against.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use elea_color::{Base, SkyTones, SubjectTones};
use elea_protocol::{MAX_MASKS, MAX_SHAPES, MAX_SUBJECTS, Mask, MaskSubject, SubjectKind};
use serde::{Deserialize, Serialize};

use crate::masks::{Full, MASK_SETTINGS, place_of};

const RECIPES: &str = include_str!("../improvements.json");

/// How far a temperature may be off that went from a picture to the light of its sensor and back: steps are 0.01.
const DRIFT: f64 = 0.006;

/// From which average on the colour around a subject is enough to be missed.
const COLOUR: f64 = 0.004;

/// What of a photo is improved. Each may have one improvement beside that of the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Improved {
    Sky,
    /// All persons, one of them or what else the photo is of.
    Subject,
}

/// What can be made of it, in the order in which that is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Improvement {
    /// Its blue gets deeper, and clouds stay as they are.
    Bluer,
    /// Its clouds stand out, and what was lost in white stays.
    Dramatic,
    /// What is not blue glows, and some of that falls on all else.
    Evening,
    /// Light falls on the subject alone.
    Brighter,
    /// The subject gets a little lighter, and what is around it darker and paler.
    StandOut,
    /// Only the subject keeps its colours.
    GreyAround,
}

/// Why an improvement does not suit a photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Unsuited {
    /// There is nothing left of the sky to bring out.
    White,
    /// It is night.
    Dark,
    /// It glows already, more than any of them would have it.
    Glowing,
    NoBlue,
    NoClouds,
    /// There is next to nothing that could glow.
    OnlyBlue,
    /// Warm light would turn it the green of a screen.
    Greenish,
    /// The subject fills the photo.
    Alone,
    /// What is around the subject has next to no colour already.
    Colourless,
}

/// An improvement on a photo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Laid {
    pub improvement: Improvement,
    /// 1 to 100.
    pub strength: u8,
    /// What it is of.
    pub subject: MaskSubject,
    /// Which of its masks are those of the improvement.
    pub masks: Vec<usize>,
}

/// Whom an improvement may be for, beside what the masks of a photo have.
#[derive(Debug, Clone, Copy, Default)]
pub struct Somebody<'a> {
    /// The persons to choose from, all of them together first; `None` while that is not known.
    pub persons: Option<&'a [MaskSubject]>,
    /// Whom the user chose last or an improvement was of: when that goes, the next one is for the same.
    pub held: Option<&'a MaskSubject>,
    /// What else the photo is of, which counts only without any persons.
    pub subject: Option<&'a MaskSubject>,
}

/// Who or what gets an improvement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForWhom {
    /// `None` while that is not known, or when there is no room for anybody.
    pub subject: Option<MaskSubject>,
    /// Whether each of the persons can have it.
    pub free: Vec<bool>,
    /// Whether masks that were made by hand are of as much as they can be.
    pub is_full: bool,
}

/// The masks of each at its full strength, without what they are of. What one does never changes once it is released,
/// or the photos that have it would be told no more; a better one gets another name.
fn recipes() -> &'static BTreeMap<Improvement, Vec<Mask>> {
    static PARSED: LazyLock<BTreeMap<Improvement, Vec<Mask>>> = LazyLock::new(|| {
        #[expect(clippy::expect_used, reason = "a test reads the same bytes")]
        serde_json::from_str(RECIPES).expect("improvements.json is valid")
    });
    &PARSED
}

impl Improved {
    #[must_use]
    pub const fn of(kind: SubjectKind) -> Self {
        match kind {
            SubjectKind::Sky => Self::Sky,
            SubjectKind::Subject | SubjectKind::Person | SubjectKind::Everyone => Self::Subject,
        }
    }

    #[must_use]
    pub const fn improvements(self) -> [Improvement; 3] {
        match self {
            Self::Sky => [Improvement::Bluer, Improvement::Dramatic, Improvement::Evening],
            Self::Subject => [Improvement::Brighter, Improvement::StandOut, Improvement::GreyAround],
        }
    }
}

/// How strong each begins on this sky, 1 to 100, if it suits it.
pub fn starts_on_sky(sky: &SkyTones) -> [(Improvement, Result<u8, Unsuited>); 3] {
    let SkyTones { lightness, clouds, chroma, red, yellow, blue, warm, lost } = *sky;
    let is_pale = chroma < 0.06;
    let none = if lost > 0.4 || (lightness > 0.93 && is_pale) {
        Some(Unsuited::White)
    } else if lightness < 0.35 && is_pale && warm < 0.3 {
        Some(Unsuited::Dark)
    } else if warm > 0.3 && chroma > 0.12 {
        Some(Unsuited::Glowing)
    } else {
        None
    };
    // The paler it is, the more it takes to be seen.
    let bluer = if blue < 0.25 { Err(Unsuited::NoBlue) } else { Ok(in_steps(120.0 - 700.0 * chroma, 40, 90)) };
    // The blue of a clear sky is less even than a grey one.
    let has_clouds = clouds >= if blue > 0.8 { 0.045 } else { 0.03 };
    let dramatic = if has_clouds { Ok(in_steps(150.0 * lightness - 45.0, 35, 90)) } else { Err(Unsuited::NoClouds) };
    let evening = if blue > 0.9 {
        Err(Unsuited::OnlyBlue)
    } else if red < yellow && chroma > 0.035 && warm < 0.05 {
        Err(Unsuited::Greenish)
    } else {
        Ok(if warm > 0.3 { 40 } else { 60 })
    };
    let starts = [(Improvement::Bluer, bluer), (Improvement::Dramatic, dramatic), (Improvement::Evening, evening)];
    starts.map(|(improvement, start)| (improvement, none.map_or(start, Err)))
}

/// The same for a subject. Only how much darker it is than what is around it counts, never how dark it is: skin has no
/// lightness that it should have.
pub fn starts_on_subject(subject: &SubjectTones) -> [(Improvement, Result<u8, Unsuited>); 3] {
    let SubjectTones { lightness, around } = *subject;
    // Nothing gets as light as a white wall or a window.
    let darker = around.map_or(0.0, |around| around.lightness.min(0.85) - lightness);
    let around = around.ok_or(Unsuited::Alone);
    let has_colour = around.and_then(|around| if around.chroma < COLOUR { Err(Unsuited::Colourless) } else { Ok(100) });
    [
        (Improvement::Brighter, Ok(in_steps(25.0 + 100.0 * darker, 35, 70))),
        (Improvement::StandOut, around.map(|_| 60)),
        (Improvement::GreyAround, has_colour),
    ]
}

impl Improvement {
    /// Its masks, for an edit that starts from `base`. All numbers have two decimals, so that each strength is told from
    /// the next one.
    #[must_use]
    pub fn masks(self, strength: u8, subject: &MaskSubject, base: Base) -> Vec<Mask> {
        let recipe = recipes().get(&self).map(Vec::as_slice).unwrap_or_default();
        let weakened = |whole: &Mask| {
            let mut mask = Mask { subject: Some(subject.clone()), ..whole.clone() };
            for amount in MASK_SETTINGS {
                if let Some(amount) = place_of(&mut mask.adjustments, amount) {
                    *amount = (*amount * f64::from(strength)).round() / 100.0;
                }
            }
            let temperature = &mut mask.adjustments.temperature;
            *temperature = (base.slider(*temperature) * 100.0).round() / 100.0;
            mask
        };
        recipe.iter().map(weakened).collect()
    }
}

/// That of `improved` among the `masks` of an edit that starts from `base`. Of several that somebody made by hand it is
/// one.
#[must_use]
pub fn improvement_in(masks: &[Mask], improved: Improved, base: Base) -> Option<Laid> {
    let subjects = Mask::subjects_of(masks).into_iter().filter(|subject| Improved::of(subject.kind) == improved);
    let mut all = subjects.flat_map(|subject| improved.improvements().map(|improvement| (subject, improvement)));
    all.find_map(|(subject, improvement)| {
        (1..=100).rev().find_map(|strength| {
            let places =
                improvement.masks(strength, subject, base).iter().map(|wanted| place_among(masks, wanted)).collect();
            Option::<Vec<usize>>::map(places, |masks| {
                let subject = subject.clone();
                Laid { improvement, strength, subject, masks }
            })
        })
    })
}

fn place_among(masks: &[Mask], wanted: &Mask) -> Option<usize> {
    masks.iter().position(|mask| {
        let temperature = mask.adjustments.temperature;
        let mut same = wanted.clone();
        same.adjustments.temperature = temperature;
        same == *mask && (temperature - wanted.adjustments.temperature).abs() <= DRIFT
    })
}

/// The `masks` of an edit with another improvement in the place of the one they have of the same, or with none: that of
/// all persons gives way to one of a single person, and that of the sky stays beside both. Masks that were made by hand
/// stay, those of `subject` as well. Refused when there is no room for it.
pub fn with_improvement(
    masks: &[Mask],
    next: Option<(Improvement, u8)>,
    subject: &MaskSubject,
    base: Base,
) -> Result<Vec<Mask>, Full> {
    let before = improvement_in(masks, Improved::of(subject.kind), base).map(|laid| laid.masks).unwrap_or_default();
    let others = |(index, mask): (usize, &Mask)| (!before.contains(&index)).then(|| mask.clone());
    let mut made: Vec<Mask> = masks.iter().enumerate().filter_map(others).collect();
    let place = before.iter().min().copied().unwrap_or(made.len());
    let added = next.map(|(improvement, strength)| improvement.masks(strength, subject, base)).unwrap_or_default();
    made.splice(place..place, added);
    if made.len() > MAX_MASKS {
        Err(Full::Masks)
    } else if made.iter().flat_map(Mask::shapes).count() > MAX_SHAPES {
        Err(Full::Shapes)
    } else if Mask::subjects_of(&made).len() > MAX_SUBJECTS {
        Err(Full::Subjects)
    } else {
        Ok(made)
    }
}

/// Whom an improvement is for in an edit with these `masks` that starts from `base`: the one that has it, or else the one
/// whom it could be for as soon as somebody chooses it.
#[must_use]
pub fn for_whom(masks: &[Mask], somebody: Somebody<'_>, base: Base) -> ForWhom {
    let laid = improvement_in(masks, Improved::Subject, base);
    // Another one takes the place of these.
    let own = laid.as_ref().map(|laid| laid.masks.as_slice()).unwrap_or_default();
    let others = (0..).zip(masks).filter(|(index, _)| !own.contains(index));
    let others: Vec<Mask> = others.map(|(_, mask)| mask.clone()).collect();
    let taken = Mask::subjects_of(&others);
    let is_full = taken.len() >= MAX_SUBJECTS;
    let is_free = |subject: &&MaskSubject| !is_full || taken.contains(subject);
    let persons = somebody.persons.unwrap_or_default();
    let is_nobody = somebody.persons.is_some_and(<[_]>::is_empty);
    let next = || {
        somebody
            .held
            .filter(is_free)
            .or_else(|| persons.iter().find(is_free))
            // Masks that were made by hand tell where somebody is as well.
            .or_else(|| {
                taken
                    .iter()
                    .copied()
                    .find(|subject| is_full && matches!(subject.kind, SubjectKind::Person | SubjectKind::Everyone))
            })
            .or_else(|| somebody.subject.filter(|_| is_nobody).filter(is_free))
            .cloned()
    };
    ForWhom {
        subject: laid.map(|laid| laid.subject).or_else(next),
        free: persons.iter().map(|person| is_free(&person)).collect(),
        is_full,
    }
}

/// In steps of 5, so that it reads like a choice.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is between the two")]
fn in_steps(strength: f64, least: u8, most: u8) -> u8 {
    ((strength.clamp(least.into(), most.into()) / 5.0).round() * 5.0) as u8
}

#[cfg(test)]
mod tests;
