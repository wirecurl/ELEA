//! What an editor shows of a photo while its light and colour change.

use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

use elea_color::{LightMap, Lut};
use elea_protocol::{Adjustments, MAX_AMOUNT};

use super::draw;
use crate::media;
use crate::model::Image;

/// The longer side of what is drawn without a graphics card, so that a change stays quick.
const PLAIN_SIDE: u32 = 1_152;

/// The picture a photo is edited on, without its edit.
#[derive(Debug)]
pub struct Darkroom {
    picture: Image,
    small: OnceLock<Image>,
    map: OnceLock<LightMap>,
}

/// Light and colour, ready for any photo to be drawn with.
#[derive(Debug, Clone)]
pub struct Development {
    adjustments: Adjustments,
    lut: Arc<Lut>,
    /// Whether the look of the light and colour is in it.
    pub complete: bool,
}

impl Darkroom {
    #[must_use]
    pub fn new(picture: Image) -> Self {
        Self { picture, small: OnceLock::new(), map: OnceLock::new() }
    }

    #[must_use]
    pub fn picture(&self) -> &Image {
        &self.picture
    }

    /// What is where in the photo, for evening out its light. The first call takes a while.
    #[must_use]
    pub fn map(&self) -> &LightMap {
        self.map.get_or_init(|| draw::light_map(&self.picture))
    }

    /// The photo with light and colour, no larger than is quick without a graphics card.
    #[must_use]
    pub fn drawn(&self, development: &Development) -> Image {
        // The picture has as many pixels as its size says, or there would be none to shrink.
        let small = || media::bounded(self.picture.clone(), Some(PLAIN_SIDE)).unwrap_or_else(|_| self.picture.clone());
        let mut picture = self.small.get_or_init(small).clone();
        draw::develop(&mut picture, &development.adjustments, &development.lut, |_| Cow::Borrowed(self.map()));
        picture
    }
}

impl Development {
    /// `lut` makes the table of light and colour, or none when their look is not to be had. Then all else is shown.
    pub(super) fn new(adjustments: &Adjustments, lut: impl Fn(&Adjustments) -> Option<Arc<Lut>>) -> Self {
        if let Some(lut) = lut(adjustments) {
            return Self { adjustments: adjustments.clone(), lut, complete: true };
        }
        let adjustments = Adjustments { look: None, ..adjustments.clone() };
        let lut = lut(&adjustments).expect("only a look can be missing");
        Self { adjustments, lut, complete: false }
    }

    #[must_use]
    pub fn lut(&self) -> &Lut {
        &self.lut
    }

    /// How far light is evened out, 0 to 1.
    #[must_use]
    pub fn even_light(&self) -> f64 {
        self.adjustments.even_light / MAX_AMOUNT
    }

    /// In stops.
    #[must_use]
    pub fn exposure(&self) -> f64 {
        self.adjustments.exposure
    }
}

#[cfg(test)]
mod tests {
    use elea_protocol::Look;

    use super::*;

    /// Dark on its left, bright on its right.
    fn room(width: u32, height: u32) -> Darkroom {
        let pixel = |x: u32| if x < width / 2 { [20, 24, 30, 255] } else { [200, 190, 180, 255] };
        Darkroom::new(Image { width, height, pixels: (0..width * height).flat_map(|at| pixel(at % width)).collect() })
    }

    fn developed(adjustments: &Adjustments) -> Development {
        Development::new(adjustments, |adjustments| draw::lut(adjustments, None, 33).map(Arc::new))
    }

    #[test]
    fn a_small_picture_is_drawn_as_the_whole_one_would_be() {
        let room = room(2400, 40);
        let even = Adjustments { even_light: 80.0, exposure: 0.5, ..Adjustments::default() };
        let development = developed(&even);
        assert_eq!((development.even_light(), development.exposure()), (0.8, 0.5));
        let small = room.drawn(&development);
        assert_eq!((small.width, small.height), (1152, 19));
        let mut whole = room.picture().clone();
        draw::develop(&mut whole, &even, development.lut(), draw::of_itself);
        for part in [1, 3, 5, 7] {
            let at = |picture: &Image| {
                let place = usize::try_from((picture.height / 2 * picture.width + picture.width * part / 8) * 4);
                picture.pixels[place.expect("a place")..][..4].to_vec()
            };
            let (small, whole) = (at(&small), at(&whole));
            assert!(small.iter().zip(&whole).all(|(one, other)| one.abs_diff(*other) < 3), "{small:?} {whole:?}");
        }
        assert_ne!(room.drawn(&developed(&Adjustments::default())), small, "each time from the photo itself");
    }

    #[test]
    fn without_its_look_all_else_is_shown() {
        let look = Look { name: "Film".to_owned(), lut: Some("0".repeat(64)), strength: 100.0 };
        let brighter = Adjustments { exposure: 1.0, ..Adjustments::default() };
        let missing = developed(&Adjustments { look: Some(look), ..brighter.clone() });
        assert!(!missing.complete && developed(&brighter).complete);
        let room = room(40, 40);
        assert_eq!(room.drawn(&missing), room.drawn(&developed(&brighter)));
    }
}
