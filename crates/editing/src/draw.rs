//! Drawing an edit here, by the definition of [`PhotoEdit`], for the time until the server has drawn it.

use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{available_parallelism, scope};

use elea_color::{Cube, Develop, EvenLight, LightMap, Lut, Space, Survey};
use elea_protocol::{Adjustments, PhotoEdit};
use image::{Rgba, RgbaImage, imageops};

use crate::raster::{Image, SizeMismatch, raster};

/// How many rows are drawn at a time, few enough to stay in the cache.
const ROWS: usize = 16;
/// The most cores that draw one picture, and the bytes below which one is done sooner by itself.
const THREADS: usize = 4;
const SHARED: usize = 1 << 18;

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

/// Adds the next pixels of a photo, RGBA, to what is known of it.
pub fn survey(survey: &mut Survey, pixels: &[u8]) {
    survey.add_8(&colors(pixels));
}

/// Changes light and colour, which `lut` is the table of in the same `space`. With even light the picture has to show the
/// whole photo, which `map` is of.
pub fn develop<'a>(
    picture: &mut Image,
    adjustments: &Adjustments,
    space: Space,
    lut: &Lut,
    map: impl FnOnce(&Image) -> Cow<'a, LightMap>,
) {
    let map = (adjustments.even_light != 0.0).then(|| map(picture));
    let full = (picture.width, picture.height);
    develop_rows(&mut picture.pixels, 0, full, adjustments, space, lut, map.as_deref());
}

/// As [`develop`], for some rows of a photo that is `full` pixels across and down, of which `row` is the first. Without
/// the `map` its light is not evened out.
pub fn develop_rows(
    pixels: &mut [u8],
    row: usize,
    full: (u32, u32),
    adjustments: &Adjustments,
    space: Space,
    lut: &Lut,
    map: Option<&LightMap>,
) {
    let even = map.map(|map| EvenLight::new(adjustments, space, lut, map, full));
    let draw = |index: usize, part: &mut [u8]| {
        let mut colors = colors(part);
        match &even {
            Some(even) => even.apply_8(&mut colors, (row + index * ROWS) * full.0 as usize),
            None => lut.apply_8(&mut colors),
        }
        for (pixel, color) in part.as_chunks_mut::<4>().0.iter_mut().zip(colors.as_chunks::<3>().0) {
            pixel[..3].copy_from_slice(color);
        }
    };
    let threads = if pixels.len() < SHARED { 1 } else { available_parallelism().map_or(1, usize::from).min(THREADS) };
    // Some cores of a phone are much faster than others, so each takes the next part when it is done with one.
    let parts = Mutex::new(pixels.chunks_mut((full.0 as usize * 4 * ROWS).max(1)).enumerate());
    let work = || {
        loop {
            let next = parts.lock().unwrap_or_else(PoisonError::into_inner).next();
            let Some((index, part)) = next else { break };
            draw(index, part);
        }
    };
    scope(|scope| {
        for _ in 1..threads {
            scope.spawn(work);
        }
        work();
    });
}

fn colors(pixels: &[u8]) -> Vec<u8> {
    pixels.as_chunks::<4>().0.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]).collect()
}

/// For [`develop`], of a photo that is drawn once.
#[must_use]
pub fn of_itself<'a>(picture: &Image, space: Space) -> Cow<'a, LightMap> {
    Cow::Owned(light_map(picture, space))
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
    use elea_protocol::CropArea;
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
        let of_itself = |photo: &Image| of_itself(photo, SPACE);
        let mut picture = chart(40, 40);
        let before = picture.clone();
        let brighter = Adjustments { exposure: 1.0, ..Adjustments::default() };
        develop(&mut picture, &brighter, SPACE, &lut(&brighter, None, SPACE, 33).expect("no look"), of_itself);
        assert_eq!((picture.width, picture.height, picture.pixels.len()), (40, 40, before.pixels.len()));
        assert!(picture.pixels[0..4] == [0, 0, 0, 255] && picture.pixels[4 * 20] > before.pixels[4 * 20]);

        let mut evened = before.clone();
        let even = Adjustments { even_light: 100.0, ..Adjustments::default() };
        develop(&mut evened, &even, SPACE, &lut(&even, None, SPACE, 33).expect("no look"), of_itself);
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
                develop(&mut picture, &vivid, space, &lut, |photo| of_itself(photo, space));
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
        let map = light_map(&photo, SPACE);
        for even_light in [0.0, 70.0] {
            let settings = Adjustments { even_light, exposure: 0.4, saturation: 30.0, ..Adjustments::default() };
            let lut = lut(&settings, None, SPACE, 17).expect("no look");
            let mut whole = photo.clone();
            develop(&mut whole, &settings, SPACE, &lut, |photo| of_itself(photo, SPACE));
            let mut parts = photo.pixels.clone();
            let map = (even_light > 0.0).then_some(&map);
            for (index, part) in parts.chunks_mut(400 * 4 * 37).enumerate() {
                develop_rows(part, index * 37, (width, height), &settings, SPACE, &lut, map);
            }
            assert!(whole.pixels == parts, "{even_light}");
            let mut colors = colors(&photo.pixels);
            match map {
                Some(map) => EvenLight::new(&settings, SPACE, &lut, map, (width, height)).apply_8(&mut colors, 0),
                None => lut.apply_8(&mut colors),
            }
            let drawn: Vec<u8> = whole.pixels.as_chunks::<4>().0.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]).collect();
            assert!(drawn == colors, "{even_light}");
        }
    }
}
