//! A part of a photo in the pixels of its file, to see there what noise reduction and sharpening do to it.

use elea_color::Space;
use elea_detail::{Amounts, Detail, MAX_AMOUNT, RADII};
use elea_protocol::PhotoEdit;
use elea_retouch::Area;

use crate::darkroom::{Darkroom, Development};
use crate::raster::Image;
use crate::spots::{Pixels, Retouching};
use crate::{draw, refine};

/// Those that need most of what is around a part.
const MOST: Amounts = Amounts {
    sharpness: MAX_AMOUNT,
    radius: RADII[1],
    protection: MAX_AMOUNT,
    noise: MAX_AMOUNT,
    color_noise: MAX_AMOUNT,
};

/// A part of a photo with its retouching, and as much around it as any amounts need.
#[derive(Debug)]
pub struct Excerpt {
    full: (u32, u32),
    part: Area,
    area: Area,
    space: Space,
    pixels: Vec<u8>,
}

impl Excerpt {
    /// `file` has all pixels of the photo in `space`, RGBA. `None` when it has not as many as `full` says or not that part.
    #[must_use]
    pub fn new(file: &[u8], full: (u32, u32), retouching: &Retouching, part: Area, space: Space) -> Option<Self> {
        let file = Pixels { size: full, bytes: file };
        let area = refine::needed(&Detail::new(&MOST, 1.0)?, part, full).filter(|_| file.is_whole())?;
        Some(Self { full, part, area, space, pixels: file.retouched(area, retouching) })
    }

    /// The part with the noise and the sharpness of the file, and without light and colour.
    #[must_use]
    pub fn plain(&self) -> Image {
        let mut pixels = cut(&self.pixels, self.area, self.part);
        draw::show_pixels(&mut pixels, self.space);
        self.image(pixels)
    }

    fn image(&self, pixels: Vec<u8>) -> Image {
        Image { width: self.part.width(), height: self.part.height(), pixels }
    }
}

impl Darkroom {
    /// A part of this photo in full size with these amounts and in light and colour, without its vignette and its grain.
    /// The excerpt is in the space of the photo.
    #[must_use]
    pub fn close_up(&self, excerpt: &Excerpt, amounts: &Amounts, development: &Development) -> Image {
        let Excerpt { full, part, area, pixels, .. } = excerpt;
        let refined = Detail::new(amounts, 1.0).and_then(|detail| refine::draw(&detail, pixels, *area, *part, *full));
        let mut pixels = refined.unwrap_or_else(|| cut(pixels, *area, *part));
        self.develop_part(&mut pixels, *part, *full, development);
        excerpt.image(pixels)
    }

    pub(crate) fn busiest(&self, edit: &PhotoEdit) -> (f64, f64) {
        let picture = self.small();
        let (width, height) = edit.turned(picture.width, picture.height);
        let crop = edit.crop_of(width, height);
        let [across, down] = [picture.width, picture.height].map(f64::from);
        let source = edit.source(across, down);
        let steps = || (0..PLACES).map(|step| (f64::from(step) / f64::from(PLACES - 1) * 2.0 - 1.0) * INNER);
        let at = |from: u32, length: u32, step: f64| f64::from(from) + (1.0 + step) * f64::from(length) / 2.0;
        let place = |right: f64, below: f64| {
            let (x, y) = source.point(at(crop.left, crop.width, right), at(crop.top, crop.height, below));
            (x / across, y / down)
        };
        let mut best = (contrast(picture, place(0.0, 0.0)), place(0.0, 0.0));
        for below in steps() {
            for right in steps() {
                let place = place(right, below);
                let worth = contrast(picture, place) * (1.0 - LESS * (right * right + below * below) / 2.0);
                if worth > best.0 {
                    best = (worth, place);
                }
            }
        }
        best.1
    }
}

/// How many places are looked at across and down, within which part of what shows.
const PLACES: u32 = 13;
const INNER: f64 = 0.8;
/// How far around each, as a part of the longer side.
const AROUND: f64 = 0.015;
/// How much less a place in a corner counts than one in the middle.
const LESS: f64 = 0.8;

/// How much the light differs from pixel to pixel around a place: what is out of focus has little of that.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to the sides of the picture")]
fn contrast(picture: &Image, (x, y): (f64, f64)) -> f64 {
    let reach = (AROUND * f64::from(picture.width.max(picture.height))).round().max(1.0) as u32;
    // Each is compared with the next one, which the last has none of.
    let range = |part: f64, side: u32| {
        let at = (part * f64::from(side)).clamp(0.0, f64::from(side - 1)) as u32;
        at.saturating_sub(reach)..(at + reach + 1).min(side - 1)
    };
    let (columns, rows) = (range(x, picture.width), range(y, picture.height));
    let pixels = picture.pixels.as_chunks::<4>().0;
    let light = |column: u32, row: u32| {
        let [red, green, blue, _] = pixels[row as usize * picture.width as usize + column as usize].map(f64::from);
        0.299 * red + 0.587 * green + 0.114 * blue
    };
    let count = f64::from(columns.end.saturating_sub(columns.start)) * f64::from(rows.end.saturating_sub(rows.start));
    let mut sum = 0.0;
    for row in rows {
        for column in columns.clone() {
            let here = light(column, row);
            sum += (here - light(column + 1, row)).abs() + (here - light(column, row + 1)).abs();
        }
    }
    sum / count.max(1.0)
}

fn cut(pixels: &[u8], outer: Area, inner: Area) -> Vec<u8> {
    refine::cut(pixels, outer, inner).flatten().copied().collect()
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Adjustments, CropArea, RedEye};

    use super::*;
    use crate::Lighting;
    use crate::spots::tests::{spot, wall};
    use crate::{draw, retouch};

    const NONE: Amounts = Amounts { sharpness: 0.0, radius: 1.0, protection: 0.0, noise: 0.0, color_noise: 0.0 };

    fn colours(adjustments: &Adjustments) -> Development {
        let table = |adjustments: &Adjustments| draw::lut(adjustments, None, elea_color::Space::Srgb, 33);
        Development::new(adjustments, Lighting::default(), |adjustments| table(adjustments).map(std::sync::Arc::new))
    }

    #[test]
    fn a_part_is_as_in_the_whole_photo_drawn_with_all_of_its_edit() {
        let file = wall((900, 600), &[[250, 160], [500, 300]]);
        let full = (file.width, file.height);
        // One in the part, one beside it that shows some of what is in it, and one at its edge.
        let spots = vec![
            spot([0.2778, 0.1778], 0.02, [0.2, 0.2]),
            spot([0.7778, 0.5556], 0.02, [-0.5, -0.36]),
            spot([0.37, 0.2667], 0.03, [0.1, 0.1]),
        ];
        let eyes = vec![RedEye { at: [0.24, 0.2], radius: 0.03, least: 1.1 }];
        let retouching = Retouching { spots, eyes };
        let adjustments = Adjustments { exposure: 0.4, clarity: 40.0, even_light: 30.0, ..Adjustments::default() };
        let part = Area { left: 210, top: 130, right: 331, bottom: 240 };
        let excerpt = Excerpt::new(&file.pixels, full, &retouching, part, Space::Srgb).expect("a part of it");
        let mut healed = file.clone();
        retouch(&mut healed, &retouching);
        assert_ne!(cut(&healed.pixels, Area::whole(full), part), cut(&file.pixels, Area::whole(full), part));
        assert_eq!(excerpt.plain().pixels, cut(&healed.pixels, Area::whole(full), part));

        let some = Amounts { sharpness: 60.0, radius: 1.5, ..NONE };
        for amounts in [NONE, some, Amounts { noise: 50.0, ..NONE }, MOST] {
            let room = Darkroom::new(file.clone()).redone(&retouching, amounts);
            let development = colours(&adjustments);
            let mut whole = room.picture().pixels.clone();
            room.develop_part(&mut whole, Area::whole(full), full, &development);
            let shown = room.close_up(&excerpt, &amounts, &development);
            assert_eq!((shown.width, shown.height), (part.width(), part.height()));
            assert!(shown.pixels == cut(&whole, Area::whole(full), part), "{amounts:?}");
        }
    }

    #[test]
    fn a_smaller_picture_of_the_photo_tells_what_is_where_in_it() {
        let file = wall((1200, 800), &[]);
        let full = (file.width, file.height);
        let half =
            Image::from(image::imageops::thumbnail(&crate::raster::raster(file.clone()).expect("a picture"), 600, 400));
        let part = Area { left: 1000, top: 300, right: 1100, bottom: 400 };
        let excerpt =
            Excerpt::new(&file.pixels, full, &Retouching::default(), part, Space::Srgb).expect("a part of it");
        let adjustments = Adjustments { even_light: 100.0, ..Adjustments::default() };
        let [large, small] =
            [file, half].map(|picture| Darkroom::new(picture).close_up(&excerpt, &NONE, &colours(&adjustments)).pixels);
        assert!(large.iter().zip(&small).all(|(one, other)| one.abs_diff(*other) <= 2));
        assert_ne!(large, excerpt.plain().pixels);
    }

    #[test]
    fn what_is_not_in_the_photo_is_refused() {
        let file = wall((60, 40), &[]);
        let part = |left, right| Area { left, top: 0, right, bottom: 40 };
        assert!(Excerpt::new(&file.pixels, (60, 40), &Retouching::default(), part(0, 60), Space::Srgb).is_some());
        assert!(Excerpt::new(&file.pixels, (60, 40), &Retouching::default(), part(10, 61), Space::Srgb).is_none());
        assert!(Excerpt::new(&file.pixels, (60, 40), &Retouching::default(), part(10, 10), Space::Srgb).is_none());
        assert!(Excerpt::new(&file.pixels[4..], (60, 40), &Retouching::default(), part(0, 60), Space::Srgb).is_none());
        assert!(Excerpt::new(&[], (0, 0), &Retouching::default(), part(0, 0), Space::Srgb).is_none());
    }

    #[test]
    fn the_busiest_place_is_in_what_shows_of_the_photo() {
        let near = |(x, y): (f64, f64), [right, down]: [f64; 2]| (x - right).abs() < 0.06 && (y - down).abs() < 0.06;
        // Dust at the top left and at the bottom right.
        let room = Darkroom::new(wall((400, 200), &[[120, 60], [330, 150]]));
        let edit = PhotoEdit::none();
        assert!(near(room.busiest(&edit), [0.3, 0.3]), "{:?}", room.busiest(&edit));
        let right = CropArea { left: 0.6, top: 0.0, width: 0.4, height: 1.0 };
        let cropped = PhotoEdit { crop: right, ..PhotoEdit::none() };
        assert!(near(room.busiest(&cropped), [0.825, 0.75]), "{:?}", room.busiest(&cropped));
        let turned = PhotoEdit { quarter_turns: 2, crop: right, ..PhotoEdit::none() };
        assert!(near(room.busiest(&turned), [0.3, 0.3]), "{:?}", room.busiest(&turned));

        let even = Image { width: 40, height: 20, pixels: vec![90; 40 * 20 * 4] };
        assert_eq!(Darkroom::new(even).busiest(&edit), (0.5, 0.5));
        assert_eq!(Darkroom::new(Image { width: 1, height: 1, pixels: vec![9; 4] }).busiest(&edit), (0.5, 0.5));
    }
}
