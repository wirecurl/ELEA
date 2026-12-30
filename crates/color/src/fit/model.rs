//! A well exposed photo, the kind styles are made on: people outdoors in daylight.

use super::picture::{Picture, Sample};
use crate::base::Base;
use crate::space::Rgb;

/// Encoded colours in 255ths and how much of the photo each covers.
const COLORS: [([f64; 3], f64); 24] = [
    ([14.0, 14.0, 14.0], 2.0),
    ([28.0, 28.0, 28.0], 4.0),
    ([45.0, 44.0, 42.0], 5.0),
    ([64.0, 63.0, 61.0], 6.0),
    ([86.0, 86.0, 86.0], 7.0),
    ([110.0, 110.0, 110.0], 7.0),
    ([135.0, 135.0, 134.0], 7.0),
    ([160.0, 160.0, 160.0], 7.0),
    ([186.0, 186.0, 187.0], 6.0),
    ([212.0, 212.0, 213.0], 5.0),
    ([235.0, 235.0, 236.0], 3.0),
    ([248.0, 248.0, 248.0], 1.0),
    ([224.0, 172.0, 143.0], 5.0),
    ([176.0, 124.0, 96.0], 4.0),
    ([112.0, 74.0, 56.0], 3.0),
    ([62.0, 82.0, 38.0], 4.0),
    ([104.0, 128.0, 62.0], 5.0),
    ([150.0, 168.0, 96.0], 3.0),
    ([84.0, 128.0, 186.0], 4.0),
    ([142.0, 178.0, 216.0], 5.0),
    ([40.0, 62.0, 98.0], 2.0),
    ([172.0, 52.0, 44.0], 2.0),
    ([206.0, 170.0, 88.0], 2.0),
    ([120.0, 92.0, 66.0], 3.0),
];

pub(super) fn picture() -> Picture {
    let whole: f64 = COLORS.iter().map(|(_, weight)| weight).sum();
    let sample = |(color, weight): (Rgb, f64)| Sample {
        color: color.map(|channel| channel / 255.0),
        weight: weight / whole,
        end: false,
    };
    Picture { samples: COLORS.into_iter().map(sample).collect(), base: Base::Picture }
}
