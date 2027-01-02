//! Improvements of the sky at a touch. Each is a recipe of masks of the sky, as strong as wanted, and nothing else: an
//! edit does not say that it has one. It is told by its masks, which have exactly the values of a recipe at some strength.
//! So every client draws it as any other edit, and once somebody changes one of its masks they are masks like all others.
//!
//! The web app follows this; `improvement-cases.json` beside this crate's manifest holds examples to test it against.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use elea_color::{Base, SkyTones};
use elea_protocol::{MAX_MASKS, MAX_SHAPES, MAX_SUBJECTS, Mask, MaskSubject, SubjectKind};
use serde::{Deserialize, Serialize};

use crate::masks::{Full, MASK_SETTINGS, place_of};

const RECIPES: &str = include_str!("../improvements.json");

/// How far a temperature may be off that went from a picture to the light of its sensor and back: steps are 0.01.
const DRIFT: f64 = 0.006;

/// What can be made of a sky, in the order in which it is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Improvement {
    /// Its blue gets deeper, and clouds stay as they are.
    Bluer,
    /// Its clouds stand out, and what was lost in white stays.
    Dramatic,
    /// What is not blue glows, and some of that falls on all else.
    Evening,
}

/// Why an improvement does not suit a sky.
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
}

/// An improvement on a photo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Laid {
    pub improvement: Improvement,
    /// 1 to 100.
    pub strength: u8,
    /// Which of its masks are those of the improvement.
    pub masks: Vec<usize>,
}

/// The masks of each at its full strength, without the sky they are of. What one does never changes once it is released,
/// or the photos that have it would be told no more; a better one gets another name.
fn recipes() -> &'static BTreeMap<Improvement, Vec<Mask>> {
    static PARSED: LazyLock<BTreeMap<Improvement, Vec<Mask>>> = LazyLock::new(|| {
        #[expect(clippy::expect_used, reason = "a test reads the same bytes")]
        serde_json::from_str(RECIPES).expect("improvements.json is valid")
    });
    &PARSED
}

impl Improvement {
    pub const ALL: [Self; 3] = [Self::Bluer, Self::Dramatic, Self::Evening];

    /// How strong it begins on this sky, 1 to 100, if it suits it.
    pub fn start(self, sky: &SkyTones) -> Result<u8, Unsuited> {
        let SkyTones { lightness, clouds, chroma, red, yellow, blue, warm, lost } = *sky;
        let is_pale = chroma < 0.06;
        if lost > 0.4 || (lightness > 0.93 && is_pale) {
            return Err(Unsuited::White);
        }
        if lightness < 0.35 && is_pale && warm < 0.3 {
            return Err(Unsuited::Dark);
        }
        if warm > 0.3 && chroma > 0.12 {
            return Err(Unsuited::Glowing);
        }
        match self {
            Self::Bluer if blue < 0.25 => Err(Unsuited::NoBlue),
            // The paler it is, the more it takes to be seen.
            Self::Bluer => Ok(in_steps(120.0 - 700.0 * chroma, 40, 90)),
            // The blue of a clear sky is less even than a grey one.
            Self::Dramatic if clouds < if blue > 0.8 { 0.045 } else { 0.03 } => Err(Unsuited::NoClouds),
            Self::Dramatic => Ok(in_steps(150.0 * lightness - 45.0, 35, 90)),
            Self::Evening if blue > 0.9 => Err(Unsuited::OnlyBlue),
            Self::Evening if red < yellow && chroma > 0.035 && warm < 0.05 => Err(Unsuited::Greenish),
            Self::Evening => Ok(if warm > 0.3 { 40 } else { 60 }),
        }
    }

    /// Its masks, for an edit that starts from `base`. All numbers have two decimals, so that each strength is told from
    /// the next one.
    #[must_use]
    pub fn masks(self, strength: u8, sky: &MaskSubject, base: Base) -> Vec<Mask> {
        let recipe = recipes().get(&self).map(Vec::as_slice).unwrap_or_default();
        let weakened = |whole: &Mask| {
            let mut mask = Mask { subject: Some(sky.clone()), ..whole.clone() };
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

/// The improvement among the `masks` of an edit that starts from `base`. Of several that somebody made by hand it is one.
#[must_use]
pub fn improvement_in(masks: &[Mask], base: Base) -> Option<Laid> {
    let skies = Mask::subjects_of(masks).into_iter().filter(|subject| subject.kind == SubjectKind::Sky);
    skies.flat_map(|sky| Improvement::ALL.map(|improvement| (sky, improvement))).find_map(|(sky, improvement)| {
        (1..=100).rev().find_map(|strength| {
            let places =
                improvement.masks(strength, sky, base).iter().map(|wanted| place_among(masks, wanted)).collect();
            Option::<Vec<usize>>::map(places, |masks| Laid { improvement, strength, masks })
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

/// The `masks` of an edit with another improvement of `sky` in the place of the one they have, or with none. All others
/// stay, those of the sky as well. Refused when there is no room for it.
pub fn with_improvement(
    masks: &[Mask],
    next: Option<(Improvement, u8)>,
    sky: &MaskSubject,
    base: Base,
) -> Result<Vec<Mask>, Full> {
    let before = improvement_in(masks, base).map(|laid| laid.masks).unwrap_or_default();
    let others = |(index, mask): (usize, &Mask)| (!before.contains(&index)).then(|| mask.clone());
    let mut made: Vec<Mask> = masks.iter().enumerate().filter_map(others).collect();
    let place = before.iter().min().copied().unwrap_or(made.len());
    let added = next.map(|(improvement, strength)| improvement.masks(strength, sky, base)).unwrap_or_default();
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

/// In steps of 5, so that it reads like a choice.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is between the two")]
fn in_steps(strength: f64, least: u8, most: u8) -> u8 {
    ((strength.clamp(least.into(), most.into()) / 5.0).round() * 5.0) as u8
}

#[cfg(test)]
mod tests;
