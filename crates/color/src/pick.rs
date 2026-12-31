//! What a tap on a photo picks from it, by its file and not by what an edit makes of that.

use elea_protocol::{Adjustments, MAX_AMOUNT, TintRange};

use crate::base::Base;
use crate::color::{Aim, oklab};
use crate::develop::{aim, balanced, balancing};
use crate::space::{Rgb, Space, apply, decode, luminance};
use crate::tint;

/// How far a patch reaches around the place that was tapped, as a part of the longer side: enough for the noise and the
/// JPEG blocks in it to even out.
const REACH: f64 = 1.0 / 150.0;
const LEAST_REACH: u32 = 2;
/// Above this a channel may have been brighter than the file can say.
const BLOWN: u8 = 252;
/// Pixels further from the middle one than so many times what half of them are belong to something else.
const APART: f64 = 2.5;
/// The light of a patch below which its colour is more that of the JPEG than of what is there.
const DARK: f64 = 0.015;
/// The colour, over its lightness in Oklab, that white balance may leave to something for that to count as grey.
const LEFT: f64 = 0.02;
/// The tolerance of a colour range to begin with. With less, dark skin loses more than light skin.
pub const NEW_TOLERANCE: f64 = 40.0;

/// The pixels of a photo that count for a place in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Patch {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// Why nothing can be picked from a patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unpicked {
    TooBright,
    TooDark,
    /// White balance cannot make it grey.
    TooColourful,
}

impl Patch {
    /// Around `place`, in parts of the longer side of a photo with so many pixels; `None` beside it.
    #[must_use]
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "checked to be in the photo")]
    pub fn around([x, y]: [f64; 2], (width, height): (u32, u32)) -> Option<Self> {
        let long = f64::from(width.max(height));
        let (x, y) = (x * long, y * long);
        if !(x >= 0.0 && y >= 0.0 && x < f64::from(width) && y < f64::from(height)) {
            return None;
        }
        let reach = ((long * REACH).round() as u32).max(LEAST_REACH);
        let along = |at: f64, side: u32| {
            let at = at as u32;
            let from = at.saturating_sub(reach);
            (from, (at + reach + 1).min(side) - from)
        };
        let ((left, width), (top, height)) = (along(x, width), along(y, height));
        Some(Self { left, top, width, height })
    }

    /// The temperature and the tint, in whole steps, with which what lies in this patch of a photo becomes grey in an edit
    /// that starts from `base`. `pixels` are those of the patch, RGBA in `space`.
    pub fn white(pixels: &[u8], space: Space, base: Base) -> Result<[f64; 2], Unpicked> {
        let color = color(pixels, space, BLOWN).ok_or(Unpicked::TooBright)?;
        if luminance(color) < DARK {
            return Err(Unpicked::TooDark);
        }
        // Not -0, which would be kept as such.
        let within = |amount: f64, most: f64| amount.clamp(-most, most).round() + 0.0;
        let [temperature, tint] = balancing(color);
        let [temperature, tint] = [within(temperature, base.furthest()), within(tint, MAX_AMOUNT)];
        let [lightness, a, b] = oklab(balanced(color, [temperature, tint]));
        if a.hypot(b) > LEFT * lightness {
            return Err(Unpicked::TooColourful);
        }
        Ok([base.slider(temperature).round() + 0.0, tint])
    }

    /// The colour ranges that change what lies in this patch of a photo with these settings; `None` where that is grey.
    /// `pixels` are those of the patch, RGBA in `space`.
    #[must_use]
    pub fn aim(pixels: &[u8], space: Space, adjustments: &Adjustments) -> Option<Aim> {
        // What is as vivid as the file can be still has its hue.
        let color = color(pixels, space, u8::MAX)?;
        aim(adjustments, color)
    }

    /// The range of colours around that of what lies in this patch of a photo. `pixels` are those of the patch, RGBA in
    /// `space`.
    pub fn range(pixels: &[u8], space: Space) -> Result<TintRange, Unpicked> {
        // White is a colour, too, and what is as vivid as the file can be still has its hue.
        let color = color(pixels, space, u8::MAX).ok_or(Unpicked::TooBright)?;
        if oklab(color)[0] < tint::DARK {
            return Err(Unpicked::TooDark);
        }
        // Not -0, which would be kept as such.
        let [red, yellow] = tint::tint(color).map(|part| (part * MAX_AMOUNT * 10.0).round() / 10.0 + 0.0);
        Ok(TintRange { red, yellow, tolerance: NEW_TOLERANCE, inverted: false })
    }
}

/// The colour of most of a patch, in linear light of the working space, by its pixels with no channel above `most`;
/// `None` when half of them have one.
fn color(pixels: &[u8], space: Space, most: u8) -> Option<Rgb> {
    let all = || pixels.as_chunks::<4>().0.iter().map(|[red, green, blue, _]| [*red, *green, *blue]);
    let known = all().filter(|pixel| pixel.iter().all(|channel| *channel <= most)).collect::<Vec<_>>();
    if known.len() * 2 <= all().len() {
        return None;
    }
    let middle = [0, 1, 2].map(|channel| middle_of(known.iter().map(|pixel| u32::from(pixel[channel])).collect()));
    let off = |pixel: &[u8; 3]| -> u32 {
        pixel.iter().zip(middle).map(|(channel, middle)| u32::from(*channel).abs_diff(middle)).sum()
    };
    let apart = f64::from(middle_of(known.iter().map(off).collect()).max(1)) * APART;
    let mut sum = [0.0; 3];
    let mut count = 0.0;
    for pixel in known.iter().filter(|pixel| f64::from(off(pixel)) <= apart) {
        for (sum, channel) in sum.iter_mut().zip(pixel) {
            *sum += decode(f64::from(*channel) / 255.0);
        }
        count += 1.0;
    }
    Some(apply(&space.to_working(), sum.map(|channel| channel / count)))
}

/// The value in the middle of some, of which there is one at least.
fn middle_of(mut values: Vec<u32>) -> u32 {
    let middle = values.len() / 2;
    *values.select_nth_unstable(middle).1
}
