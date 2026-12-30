//! Where a pupil is looked for: in the preview that is there already, and in the file when that does not tell for sure.

use crate::Place;
use crate::eye::{EYE_RADII, Eye};
use crate::photo::{Area, Photo};
use crate::pupil::{drawn, find_eye, searched};

/// From which radius on a pupil in a preview is found as surely as in the file, in pixels of the preview. A smaller one
/// may be missed or wrong there, even in a preview as large as the photo, which has lost some of its colour.
const SURE: f64 = 4.0;
/// The largest that is looked for in the file, which may be larger than the preview has told.
const MOST: f64 = 2.0 * SURE;
/// How far from where somebody points one is looked for at most: on a small screen that is close.
const FARTHEST: f64 = 0.03;

/// A place in a photo where somebody points at a pupil, in parts of its longer side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EyeSearch {
    pub at: Place,
    /// How far away from there it may be.
    pub reach: f64,
    /// The longer side of the preview that was not sure, for a search in the file.
    pub unsure: Option<u32>,
}

/// What is at such a place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EyeFound {
    pub eye: Option<Eye>,
    /// Otherwise the file has to tell.
    pub is_sure: bool,
}

impl EyeSearch {
    /// Begins in the preview.
    #[must_use]
    pub fn new(at: Place, reach: f64) -> Self {
        Self { at, reach: reach.min(FARTHEST), unsure: None }
    }

    /// Goes on in the file after a preview of `size` pixels.
    #[must_use]
    pub fn in_file(self, size: (u32, u32)) -> Self {
        Self { unsure: Some(size.0.max(size.1)), ..self }
    }

    fn most(&self) -> f64 {
        self.unsure.map_or(EYE_RADII[1], |preview| MOST / f64::from(preview))
    }

    /// The part of a picture of `size` pixels that [`Self::run`] reads.
    #[must_use]
    pub fn area(&self, size: (u32, u32)) -> Area {
        searched(size, self.at, self.reach, self.most())
    }

    /// Looks in the preview or the file.
    pub fn run<P: Photo>(&self, picture: &P) -> Result<EyeFound, P::Error> {
        let eye = find_eye(picture, self.at, self.reach, self.most())?;
        let (width, height) = picture.size();
        let is_large = |eye: Eye| eye.radius * f64::from(width.max(height)) >= drawn(SURE);
        Ok(EyeFound { eye, is_sure: self.unsure.is_some() || eye.is_some_and(is_large) })
    }
}
