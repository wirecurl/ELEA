//! How the exposures of an edit change light. Those of a photo, its masks and its style add up, so all of them do it the
//! same way, and the one that was there first decides.

use serde::{Deserialize, Serialize};

use crate::adjustments::{Adjustments, PROCESS};
use crate::edit::EditStyle;
use crate::masks::Mask;

/// From which `editing` of the server on [`PROCESS`] is known. Before, it refuses an edit that mentions it.
pub const PROCESS_SINCE: u32 = 12;

/// The [`Adjustments::process`] of an exposure where there was none, on a server with this `editing`.
#[must_use]
pub fn newest_process(editing: u32) -> Option<u8> {
    (editing >= PROCESS_SINCE).then_some(PROCESS)
}

/// What a further exposure of a photo gets as its [`Adjustments::process`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Exposing {
    /// That of the exposure there is.
    Again(Option<u8>),
    /// There is none yet: one that comes with a style keeps its own, any other gets this.
    First(Option<u8>),
}

impl Exposing {
    /// Of a photo with these settings and masks. `newest` is what [`newest_process`] gives.
    #[must_use]
    pub fn of(adjustments: &Adjustments, masks: &[Mask], newest: Option<u8>) -> Self {
        if adjustments.exposure != 0.0 || are_exposed(masks) {
            Self::Again(adjustments.process)
        } else {
            Self::First(newest)
        }
    }

    /// For an exposure set by hand.
    #[must_use]
    pub fn process(self) -> Option<u8> {
        let (Self::Again(process) | Self::First(process)) = self;
        process
    }

    /// For what is found for the photo with `style`, whose exposure adds to that of the photo.
    #[must_use]
    pub fn process_with(self, style: &Adjustments) -> Option<u8> {
        match self {
            Self::First(_) if style.exposure != 0.0 => style.process,
            _ => self.process(),
        }
    }
}

fn are_exposed(masks: &[Mask]) -> bool {
    masks.iter().any(|mask| mask.adjustments.exposure != 0.0)
}

/// Makes light and colour of a photo and the style in them agree with its masks on how exposure changes light, after a
/// change that `before` tells the state before of, if there was one. Where nothing has an exposure, no word is left.
pub fn settle(adjustments: &mut Adjustments, style: Option<&mut EditStyle>, masks: &[Mask], before: Option<Exposing>) {
    let of_style = style.into_iter().flat_map(|style| [&mut style.own, &mut style.fitted]);
    if are_exposed(masks) {
        if let Some(before) = before {
            adjustments.process = before.process();
        }
        let process = adjustments.process;
        of_style.for_each(|settings| settings.process = process);
    } else {
        for settings in of_style.chain([adjustments]) {
            settings.process = settings.process.filter(|_| settings.exposure != 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    /// The file is for the tests of other clients.
    #[test]
    fn the_shared_cases_hold() {
        #[derive(Debug, Clone, PartialEq, Deserialize)]
        struct State {
            #[serde(default)]
            adjustments: Adjustments,
            style: Option<EditStyle>,
            #[serde(default)]
            masks: Vec<Mask>,
        }
        #[derive(Deserialize)]
        struct Case {
            name: String,
            editing: u32,
            before: Option<State>,
            after: State,
            result: State,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../process-cases.json")).expect("the cases are readable");
        for Case { name, editing, before, after, result } in cases {
            let exposing = |state: State| Exposing::of(&state.adjustments, &state.masks, newest_process(editing));
            let mut settled = after;
            let State { adjustments, style, masks } = &mut settled;
            settle(adjustments, style.as_mut(), masks, before.map(exposing));
            assert_eq!(settled, result, "{name}");
        }
    }

    #[test]
    fn an_exposure_that_comes_with_a_style_keeps_its_own_way_unless_the_photo_has_one() {
        let exposed = |process| Adjustments { exposure: 1.0, process, ..Adjustments::default() };
        let plain = Adjustments { contrast: 5.0, ..Adjustments::default() };
        let newest = newest_process(PROCESS_SINCE);
        for process in [None, newest] {
            let other = if process.is_none() { newest } else { None };
            assert_eq!(Exposing::of(&plain, &[], newest).process_with(&exposed(process)), process);
            assert_eq!(Exposing::of(&exposed(process), &[], newest).process_with(&exposed(other)), process);
        }
        assert_eq!(Exposing::of(&plain, &[], newest).process_with(&plain), newest);
        assert_eq!(Exposing::of(&plain, &[], newest_process(PROCESS_SINCE - 1)).process_with(&plain), None);
    }
}
