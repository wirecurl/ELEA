//! Drawing an edit here, by the definition of [`PhotoEdit`], for the time until the server has drawn it.

use std::sync::Arc;

use elea_color::{
    Corners, Cube, DetailMap, DetailSurvey, Develop, GrainPattern, Grains, LightMap, LocalLight, Lut, Maps, Needs,
    Space, Survey, shared,
};
use elea_protocol::{Adjustments, PhotoEdit, Vignette};
use image::{Rgba, RgbaImage, imageops, imageops::FilterType};

use crate::raster::{Image, SizeMismatch, raster};

/// How many rows are drawn at a time, few enough to stay in the cache.
const ROWS: usize = 16;
/// The bytes below which one core is done sooner by itself.
const SMALL: usize = 1 << 18;

/// The maps of a photo that is drawn once.
#[derive(Debug)]
pub struct OwnMaps {
    light: Option<LightMap>,
    detail: Option<DetailMap>,
}

impl OwnMaps {
    /// What `adjustments` need to know of a whole photo.
    #[must_use]
    pub fn of(picture: &Image, adjustments: &Adjustments, space: Space) -> Self {
        let needs = Needs::of(adjustments);
        Self {
            light: needs.light.then(|| light_map(picture, space)),
            detail: needs.detail.then(|| detail_map(picture, space)),
        }
    }

    #[must_use]
    pub fn maps(&self) -> Maps<'_> {
        Maps { light: self.light.as_ref(), detail: self.detail.as_ref() }
    }
}

/// Turns a picture clockwise by quarters.
pub fn turned(picture: Image, quarters: u8) -> Result<Image, SizeMismatch> {
    let picture = raster(picture)?;
    Ok(Image::from(match quarters % 4 {
        0 => picture,
        1 => imageops::rotate90(&picture),
        2 => imageops::rotate180(&picture),
        _ => imageops::rotate270(&picture),
    }))
}

/// Turns, mirrors, straightens and crops the picture of a file.
pub fn cropped(picture: Image, edit: &PhotoEdit) -> Result<Image, SizeMismatch> {
    let mut picture = raster(picture)?;
    if edit.mirrored {
        imageops::flip_horizontal_in_place(&mut picture);
    }
    let picture = raster(turned(picture.into(), edit.quarter_turns)?)?;
    let crop = edit.crop_of(picture.width(), picture.height());
    if edit.straighten == 0.0 {
        return Ok(Image::from(imageops::crop_imm(&picture, crop.left, crop.top, crop.width, crop.height).to_image()));
    }
    let size = (f64::from(picture.width()), f64::from(picture.height()));
    Ok(Image::from(RgbaImage::from_fn(crop.width, crop.height, |x, y| {
        let (x, y) = (f64::from(crop.left + x) + 0.5, f64::from(crop.top + y) + 0.5);
        let (x, y) = edit.source_of(x, y, size);
        sample(&picture, x - 0.5, y - 0.5)
    })))
}

/// What settings of light and colour do to the numbers of a picture in `space`, sampled `size` times along each side;
/// `None` with a look this version does not have. `look` is the table of an imported one.
#[must_use]
pub fn lut(adjustments: &Adjustments, look: Option<Arc<Cube>>, space: Space, size: usize) -> Option<Lut> {
    let develop = Develop::new(adjustments, look).ok()?;
    Some(Lut::new(&develop, space, size))
}

/// What is where in a whole photo, to even out its light by.
#[must_use]
pub fn light_map(picture: &Image, space: Space) -> LightMap {
    let mut survey = Survey::new((picture.width, picture.height), space);
    self::survey(&mut survey, &picture.pixels);
    survey.map()
}

/// What is where in a whole photo, for its texture, its clarity and its haze.
#[must_use]
pub fn detail_map(picture: &Image, space: Space) -> DetailMap {
    let mut survey = DetailSurvey::new((picture.width, picture.height), space);
    survey_detail(&mut survey, &picture.pixels);
    survey.map()
}

/// Adds the next pixels of a photo, RGBA, to what is known of it.
pub fn survey(survey: &mut Survey, pixels: &[u8]) {
    survey.add_8(&colors(pixels));
}

/// As [`survey`], for what is known of its detail.
pub fn survey_detail(survey: &mut DetailSurvey, pixels: &[u8]) {
    survey.add_8(&colors(pixels));
}

/// Changes light and colour, which `lut` is the table of in the same `space`. With `maps` the picture has to show the
/// whole photo they are of; what one is missing for is left out.
pub fn develop(picture: &mut Image, adjustments: &Adjustments, space: Space, lut: &Lut, maps: Maps) {
    let full = (picture.width, picture.height);
    develop_rows(&mut picture.pixels, 0, full, adjustments, space, lut, maps);
}

/// What `edit` shows of a picture of the whole photo in light and colour, in `size` pixels and with what comes last.
/// `grain` is that of the edit in this size.
pub fn shown(
    picture: Image,
    edit: &PhotoEdit,
    size: (u32, u32),
    grain: Option<&GrainPattern>,
) -> Result<Image, SizeMismatch> {
    let part = raster(cropped(picture, edit)?)?;
    let mut shown = Image::from(imageops::resize(&part, size.0, size.1, FilterType::Triangle));
    vignette(&mut shown, &edit.adjustments.vignette);
    if let Some(grain) = grain {
        grain.apply_8(edit.adjustments.grain.amount, &mut shown.pixels, 4, 0);
    }
    Ok(shown)
}

/// Draws what comes last in a photo that is cropped already: its vignette, and grain over that.
pub fn finish(picture: &mut Image, adjustments: &Adjustments) {
    vignette(picture, &adjustments.vignette);
    if let Some(grains) = Grains::new(&adjustments.grain, (picture.width, picture.height)) {
        grains.apply_8(&mut picture.pixels, 4, 0);
    }
}

pub(crate) fn vignette(picture: &mut Image, vignette: &Vignette) {
    if let Some(corners) = Corners::new(vignette, (picture.width, picture.height)) {
        corners.apply_8(&mut picture.pixels, 4, 0);
    }
}

/// A vignette as what is laid over a picture of this `size` that is cropped already, black or white and in part
/// transparent, with the alpha in the colour; `None` without one.
#[must_use]
pub fn veil(vignette: &Vignette, size: (u32, u32)) -> Option<Image> {
    let white = if vignette.amount > 0.0 { u8::MAX } else { 0 };
    let parts = Corners::new(vignette, size)?.veil();
    let pixels = parts.into_iter().flat_map(|part| [part & white, part & white, part & white, part]).collect();
    Some(Image { width: size.0, height: size.1, pixels })
}

/// As [`develop`], for some rows of a photo that is `full` pixels across and down, of which `row` is the first.
pub fn develop_rows(
    pixels: &mut [u8],
    row: usize,
    full: (u32, u32),
    adjustments: &Adjustments,
    space: Space,
    lut: &Lut,
    maps: Maps,
) {
    let has_maps = maps.light.is_some() || maps.detail.is_some();
    let local = has_maps.then(|| LocalLight::new(adjustments, space, lut, maps, full));
    let is_small = pixels.len() < SMALL;
    let draw = |(index, part): (usize, &mut [u8])| {
        let mut colors = colors(part);
        match &local {
            Some(local) => local.apply_8(&mut colors, (row + index * ROWS) * full.0 as usize),
            None => lut.apply_8(&mut colors),
        }
        for (pixel, color) in part.as_chunks_mut::<4>().0.iter_mut().zip(colors.as_chunks::<3>().0) {
            pixel[..3].copy_from_slice(color);
        }
    };
    let parts = pixels.chunks_mut((full.0 as usize * 4 * ROWS).max(1)).enumerate();
    if is_small {
        parts.for_each(draw);
    } else {
        shared(parts, draw);
    }
}

fn colors(pixels: &[u8]) -> Vec<u8> {
    pixels.as_chunks::<4>().0.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]).collect()
}

/// The bicubic mean of the pixels around a point, where whole numbers are the centres of pixels. Those at the edge
/// go on beyond it.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "every value is clamped to its range")]
fn sample(picture: &RgbaImage, x: f64, y: f64) -> Rgba<u8> {
    let (left, top) = (x.floor(), y.floor());
    let (across, down) = (weights(x - left), weights(y - top));
    let last = (f64::from(picture.width() - 1), f64::from(picture.height() - 1));
    let mut sums = [0.0; 4];
    for (row, down) in (-1_i32..).zip(down) {
        let y = (top + f64::from(row)).clamp(0.0, last.1) as u32;
        for (column, across) in (-1_i32..).zip(across) {
            let x = (left + f64::from(column)).clamp(0.0, last.0) as u32;
            let weight = across * down;
            for (sum, channel) in sums.iter_mut().zip(picture.get_pixel(x, y).0) {
                *sum += weight * f64::from(channel);
            }
        }
    }
    Rgba(sums.map(|sum| sum.round().clamp(0.0, 255.0) as u8))
}

/// How much the pixels before, at, after and two after a point count that is `part` of the way from one to the next
/// (Catmull-Rom).
fn weights(part: f64) -> [f64; 4] {
    let (square, cube) = (part * part, part * part * part);
    let twice =
        [-part + 2.0 * square - cube, 2.0 - 5.0 * square + 3.0 * cube, part + 4.0 * square - 3.0 * cube, cube - square];
    twice.map(|weight| weight / 2.0)
}

#[cfg(test)]
mod tests {
    use elea_protocol::{CropArea, Grain};
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        width: u32,
        height: u32,
        edit: PhotoEdit,
        result: Size,
        points: Vec<Point>,
    }

    #[derive(Deserialize)]
    struct Size {
        width: u32,
        height: u32,
    }

    #[derive(Deserialize)]
    struct Point {
        pixel: [u32; 2],
        /// The point of the file, with the first pixel from 0 to 1.
        shows: [f64; 2],
    }

    /// Each pixel says where it is: four steps of red a column, four of green a row.
    fn chart(width: u32, height: u32) -> Image {
        let color = |x: u32, y: u32| [x * 4, y * 4].map(|channel| u8::try_from(channel).expect("a small picture"));
        Image::from(RgbaImage::from_fn(width, height, |x, y| {
            let [red, green] = color(x, y);
            Rgba([red, green, 0, 255])
        }))
    }

    #[test]
    fn a_veil_is_what_the_vignette_lays_over_the_picture() {
        let with = |amount| Vignette { amount, ..Vignette::default() };
        assert!(veil(&with(0.0), (30, 20)).is_none());
        for (amount, white) in [(-80.0, 0.0), (80.0, 1.0)] {
            let veil = veil(&with(amount), (30, 20)).expect("a vignette");
            assert_eq!((veil.width, veil.height, veil.pixels.len()), (30, 20, 30 * 20 * 4));
            let mut drawn = Image { pixels: [100, 150, 200, 255].repeat(30 * 20), ..veil.clone() };
            vignette(&mut drawn, &with(amount));
            for (veil, drawn) in veil.pixels.as_chunks::<4>().0.iter().zip(drawn.pixels.as_chunks::<4>().0) {
                let part = f64::from(veil[3]) / 255.0;
                assert_eq!(f64::from(veil[0]), white * f64::from(veil[3]), "with the alpha in the colour");
                for (before, after) in [100.0, 150.0, 200.0].into_iter().zip(drawn) {
                    let laid = f64::from(veil[0]) + before * (1.0 - part);
                    assert!((laid - f64::from(*after)).abs() <= 1.0, "{laid} for {after}");
                }
            }
            assert!(veil.pixels[3] > veil.pixels[(10 * 30 + 15) * 4 + 3], "most in the corner");
        }
    }

    #[test]
    fn draws_what_the_shared_cases_say() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../protocol/edit-cases.json")).expect("the cases are readable");
        assert!(!cases.is_empty());
        for Case { width, height, edit, result, points } in cases {
            let drawn = raster(cropped(chart(width, height), &edit).expect("draw")).expect("raster");
            assert_eq!(drawn.dimensions(), (result.width, result.height), "{edit:?}");
            for Point { pixel: [x, y], shows } in points {
                let Rgba([red, green, _, alpha]) = *drawn.get_pixel(x, y);
                let most = [f64::from(width - 1), f64::from(height - 1)];
                for (channel, (at, most)) in [red, green].into_iter().zip(shows.into_iter().zip(most)) {
                    let expected = (at - 0.5).clamp(0.0, most) * 4.0;
                    let off = (f64::from(channel) - expected).abs();
                    // Beside the edge the filter also sees the pixels repeated there.
                    let allowed = if at < 2.0 || at > most - 1.0 { 1.5 } else { 0.6 };
                    assert!(off <= allowed, "{edit:?} at {x}, {y}: {channel} instead of {expected}");
                }
                assert_eq!(alpha, 255);
            }
        }
    }

    #[test]
    fn a_tiny_and_a_very_wide_picture_can_be_drawn() {
        let edit = PhotoEdit { quarter_turns: 1, straighten: 10.0, ..PhotoEdit::none() };
        for (width, height) in [(1, 1), (60, 1), (1, 60)] {
            let drawn = cropped(chart(width, height), &edit).expect("draw");
            assert_eq!((drawn.width, drawn.height), (height, width));
        }
        let sliver = PhotoEdit { crop: CropArea { left: 0.999, ..CropArea::WHOLE }, ..PhotoEdit::none() };
        let sliver = PhotoEdit { crop: CropArea { width: 0.001, ..sliver.crop }, ..sliver };
        assert_eq!(cropped(chart(60, 2), &sliver).expect("draw").width, 1);
    }

    #[test]
    fn light_and_colour_change_the_colours_alone() {
        const SPACE: Space = Space::Srgb;
        let mut picture = chart(40, 40);
        let before = picture.clone();
        let brighter = Adjustments { exposure: 1.0, ..Adjustments::default() };
        develop(&mut picture, &brighter, SPACE, &lut(&brighter, None, SPACE, 33).expect("no look"), Maps::default());
        assert_eq!((picture.width, picture.height, picture.pixels.len()), (40, 40, before.pixels.len()));
        assert!(picture.pixels[0..4] == [0, 0, 0, 255] && picture.pixels[4 * 20] > before.pixels[4 * 20]);

        let mut evened = before.clone();
        let even = Adjustments { even_light: 100.0, ..Adjustments::default() };
        let maps = OwnMaps::of(&before, &even, SPACE);
        develop(&mut evened, &even, SPACE, &lut(&even, None, SPACE, 33).expect("no look"), maps.maps());
        let light = |picture: &Image| picture.pixels.as_chunks::<4>().0[5 * 40 + 5];
        assert!(light(&evened)[0] > light(&before)[0] && light(&evened)[3] == 255);

        let look = elea_protocol::Look { name: "Gone".to_owned(), lut: Some("0".repeat(64)), strength: 100.0 };
        let unknown = Adjustments { look: Some(look), ..Adjustments::default() };
        assert!(lut(&unknown, None, SPACE, 33).is_none());
    }

    #[test]
    fn the_numbers_of_a_picture_mean_what_its_space_says() {
        let picture = Image { width: 2, height: 1, pixels: vec![200, 60, 40, 255, 120, 120, 120, 255] };
        for vivid in [
            Adjustments { saturation: 40.0, ..Adjustments::default() },
            Adjustments { saturation: 40.0, even_light: 60.0, ..Adjustments::default() },
        ] {
            let [srgb, p3] = [Space::Srgb, Space::DisplayP3].map(|space| {
                let mut picture = picture.clone();
                let lut = lut(&vivid, None, space, 33).expect("no look");
                let maps = OwnMaps::of(&picture, &vivid, space);
                develop(&mut picture, &vivid, space, &lut, maps.maps());
                picture.pixels
            });
            assert_ne!(srgb[..3], p3[..3]);
            assert!(srgb[4..].iter().zip(&p3[4..]).all(|(one, other)| one.abs_diff(*other) < 2), "{srgb:?} {p3:?}");
        }
    }

    #[test]
    fn a_photo_is_the_same_whole_and_in_parts() {
        const SPACE: Space = Space::Srgb;
        let (width, height) = (400, 300);
        let pixel =
            |at: u32| [at % 251, at / width % 199, at * 7 % 241].map(|channel| u8::try_from(channel).expect("small"));
        let pixels = (0..width * height).flat_map(|at| pixel(at).into_iter().chain([255])).collect();
        let photo = Image { width, height, pixels };
        let plain = Adjustments { exposure: 0.4, saturation: 30.0, ..Adjustments::default() };
        for settings in [
            plain.clone(),
            Adjustments { even_light: 70.0, ..plain.clone() },
            Adjustments { texture: 60.0, clarity: -40.0, dehaze: 50.0, ..plain.clone() },
            Adjustments { even_light: 40.0, clarity: 80.0, ..plain },
        ] {
            let lut = lut(&settings, None, SPACE, 17).expect("no look");
            let own = OwnMaps::of(&photo, &settings, SPACE);
            let maps = own.maps();
            let mut whole = photo.clone();
            develop(&mut whole, &settings, SPACE, &lut, maps);
            let mut parts = photo.pixels.clone();
            for (index, part) in parts.chunks_mut(400 * 4 * 37).enumerate() {
                develop_rows(part, index * 37, (width, height), &settings, SPACE, &lut, maps);
            }
            assert!(whole.pixels == parts, "{settings:?}");
            let mut colors = colors(&photo.pixels);
            if Needs::of(&settings).nothing() {
                lut.apply_8(&mut colors);
            } else {
                LocalLight::new(&settings, SPACE, &lut, maps, (width, height)).apply_8(&mut colors, 0);
            }
            let drawn: Vec<u8> = whole.pixels.as_chunks::<4>().0.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]).collect();
            assert!(drawn == colors, "{settings:?}");
        }
    }

    #[test]
    fn a_vignette_darkens_the_corners_alone() {
        let grey = Image { width: 60, height: 40, pixels: vec![200; 60 * 40 * 4] };
        let mut picture = grey.clone();
        vignette(&mut picture, &Vignette { amount: -80.0, ..Vignette::default() });
        let at = |x: usize, y: usize| picture.pixels.as_chunks::<4>().0[y * 60 + x];
        assert_eq!(at(30, 20), [200; 4]);
        assert!([(0, 0), (59, 0), (0, 39), (59, 39)].iter().all(|(x, y)| at(*x, *y)[0] < 120 && at(*x, *y)[3] == 200));
        let mut plain = grey.clone();
        vignette(&mut plain, &Vignette { amount: 0.0, midpoint: 10.0, ..Vignette::default() });
        assert_eq!(plain, grey);
    }

    #[test]
    fn grain_lies_over_the_vignette() {
        let grey = Image { width: 90, height: 60, pixels: vec![200; 90 * 60 * 4] };
        let vignette = Vignette { amount: -100.0, ..Vignette::default() };
        let grain = Grain { amount: 100.0, ..Grain::default() };
        let mut dark = grey.clone();
        finish(&mut dark, &Adjustments { vignette, ..Adjustments::default() });
        let mut both = grey.clone();
        finish(&mut both, &Adjustments { vignette, grain, ..Adjustments::default() });
        assert!(both != dark && both.pixels.iter().skip(3).step_by(4).all(|alpha| *alpha == 200));
        Grains::new(&grain, (90, 60)).expect("an amount").apply_8(&mut dark.pixels, 4, 0);
        assert_eq!(both, dark);
        let mut plain = grey.clone();
        finish(&mut plain, &Adjustments { grain: Grain { size: 90.0, ..Grain::default() }, ..Adjustments::default() });
        assert_eq!(plain, grey);
    }

    #[test]
    fn what_a_screen_shows_is_as_large_as_asked() {
        let photo = chart(60, 40);
        let grain = Grain { amount: 60.0, ..Grain::default() };
        let vignette = Vignette { amount: 50.0, ..Vignette::default() };
        let crop = CropArea { left: 0.5, top: 0.0, width: 0.5, height: 1.0 };
        let adjustments = Adjustments { vignette, grain, ..Adjustments::default() };
        let edit = PhotoEdit { mirrored: true, crop, adjustments, ..PhotoEdit::none() };
        let pattern = GrainPattern::new(&grain, (30, 40)).expect("an amount");
        let mut whole = cropped(photo.clone(), &edit).expect("a picture");
        finish(&mut whole, &edit.adjustments);
        let same = shown(photo.clone(), &edit, (30, 40), Some(&pattern)).expect("a picture");
        // The pattern is rounded.
        assert!(same.pixels.iter().zip(&whole.pixels).all(|(one, other)| one.abs_diff(*other) <= 1));

        let small = shown(photo.clone(), &edit, (15, 20), None).expect("a picture");
        assert_eq!((small.width, small.height, small.pixels.len()), (15, 20, 15 * 20 * 4));
        let broken = Image { width: 61, ..photo };
        assert!(shown(broken, &edit, (15, 20), None).is_err());
    }
}
