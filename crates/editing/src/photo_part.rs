//! A part of a photo with its retouching, where the rest of its pixels is not at hand but can be read.

use std::sync::Arc;

use elea_detail::Detail;
use elea_retouch::{Area, Parts, colors, needed};

use crate::refine;
use crate::spots::{Drawable, Retouching, cut, finish, has_all, lay};

/// A part of a photo with its retouching.
#[derive(Debug, Clone)]
pub struct PhotoPart {
    /// Of all of the photo.
    size: (u32, u32),
    area: Area,
    /// Its pixels as the file has them, RGBA.
    file: Arc<Vec<u8>>,
    retouching: Retouching,
    /// The same with that.
    healed: Arc<Vec<u8>>,
}

impl PhotoPart {
    /// The pixels of the file in an area of a photo of `size`, RGBA, without retouching yet. `None` when that is not in
    /// the photo or has not as many.
    #[must_use]
    pub fn new(pixels: Vec<u8>, area: Area, size: (u32, u32)) -> Option<Self> {
        let is_part = !area.is_empty() && area.within(Area::whole(size)) == area;
        let file = Arc::new(pixels);
        (is_part && has_all(&file, area)).then(|| Self {
            size,
            area,
            healed: Arc::clone(&file),
            file,
            retouching: Retouching::default(),
        })
    }

    /// The pixels of all of the photo, across and down.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// What else of the file [`Self::retouched`] has to be told, from top to bottom. As each time a file is read takes
    /// reading all above, what is close together is one area, of at most so many pixels if it can be.
    #[must_use]
    pub fn needed(&self, retouching: &Retouching, most: u64) -> Vec<Area> {
        let Some(steps) = self.steps(retouching) else { return Vec::new() };
        let mut areas: Vec<_> = steps.needed.into_iter().filter(|area| !self.has(*area)).collect();
        areas.sort_by_key(|area| (area.top, area.left));
        areas.dedup();
        let mut together: Vec<Area> = Vec::new();
        for area in areas {
            match together.last_mut().map(|last| (around(*last, area), last)) {
                Some((both, last)) if u64::from(both.width()) * u64::from(both.height()) <= most => *last = both,
                _ => together.push(area),
            }
        }
        together
    }

    /// The same part with this `retouching` in the place of what it has, as it is in the file when the photo cannot have
    /// that. Only what differs is drawn. `others` are the pixels of what is [needed](Self::needed); `None` if some of that
    /// is missing.
    #[must_use]
    pub fn retouched(&self, retouching: &Retouching, others: Vec<(Area, Vec<u8>)>) -> Option<Self> {
        let with = |healed| Self { healed, retouching: retouching.clone(), file: Arc::clone(&self.file), ..*self };
        let Some(Steps { drawable, changes, needed }) = self.steps(retouching).filter(|_| !retouching.is_empty())
        else {
            return Some(with(Arc::clone(&self.file)));
        };
        let mut parts = Parts::new(self.size);
        let own = needed.into_iter().filter(|area| self.has(*area));
        for (area, pixels) in own.map(|area| (area, cut(&self.file, self.area, area))).chain(others) {
            parts.add(area, colors(&pixels, 4)).then_some(())?;
        }
        let mut healed = Arc::clone(&self.healed);
        let pixels = Arc::make_mut(&mut healed);
        // They may overlap, so each is done before the next one begins.
        for area in changes {
            let mut drawn = cut(&self.file, self.area, area);
            finish(&mut drawn, area, drawable.healed(&parts, area).ok()?, &drawable);
            lay(pixels, self.area, [(area, drawn)]);
        }
        Some(with(healed))
    }

    /// The pixels of an area in this part, RGBA, as `detail` has them; `None` if this has not all that
    /// [takes](refine::needed).
    #[must_use]
    pub fn pixels(&self, detail: Option<&Detail>, area: Area) -> Option<Vec<u8>> {
        match detail {
            Some(detail) => refine::draw(detail, &self.healed, self.area, area, self.size),
            None => (!area.is_empty() && self.has(area)).then(|| cut(&self.healed, self.area, area)),
        }
    }

    fn has(&self, area: Area) -> bool {
        area.within(self.area) == area
    }

    /// `None` when the photo cannot have that.
    fn steps(&self, retouching: &Retouching) -> Option<Steps> {
        let drawable = Drawable::new(retouching, self.size)?;
        // What the photo could not have was not drawn.
        let before = Drawable::new(&self.retouching, self.size);
        let before = before.or_else(|| Drawable::new(&Retouching::default(), self.size))?;
        let changes = drawable.changes(&before).into_iter().map(|area| area.within(self.area));
        let changes: Vec<_> = changes.filter(|area| !area.is_empty()).collect();
        let needed = changes.iter().flat_map(|area| needed(&drawable.spots, self.size, *area)).collect();
        Some(Steps { drawable, changes, needed })
    }
}

/// How one retouching gets another.
struct Steps {
    drawable: Drawable,
    /// Where the part looks different.
    changes: Vec<Area>,
    /// What of the file it takes to draw that.
    needed: Vec<Area>,
}

fn around(one: Area, other: Area) -> Area {
    Area {
        left: one.left.min(other.left),
        top: one.top.min(other.top),
        right: one.right.max(other.right),
        bottom: one.bottom.max(other.bottom),
    }
}

#[cfg(test)]
mod tests {
    use elea_detail::Amounts;
    use elea_protocol::{RedEye, RetouchSpot};

    use super::*;
    use crate::Image;
    use crate::retouch;
    use crate::spots::tests::{spot, wall, with_spots};

    const SIZE: (u32, u32) = (900, 600);
    const MOST: u64 = 100_000;
    const AREA: Area = Area { left: 210, top: 130, right: 331, bottom: 240 };

    fn file() -> Image {
        glowing(wall(SIZE, &[[250, 160], [326, 236], [700, 500]]), &[[216, 180], [333, 180], [300, 210]])
    }

    /// With red pupils of 20 pixels across.
    fn glowing(mut wall: Image, places: &[[u32; 2]]) -> Image {
        let width = wall.width;
        for (pixel, index) in wall.pixels.as_chunks_mut::<4>().0.iter_mut().zip(0..) {
            let (x, y) = (index % width, index / width);
            if places.iter().any(|[across, down]| x.abs_diff(*across).max(y.abs_diff(*down)) < 10) {
                *pixel = [200, 40, 50, 255];
            }
        }
        wall
    }

    fn read(Image { width, height, pixels }: &Image, area: Area) -> Vec<u8> {
        cut(pixels, Area::whole((*width, *height)), area)
    }

    fn part_of(file: &Image, area: Area) -> PhotoPart {
        PhotoPart::new(read(file, area), area, (file.width, file.height)).expect("a part of it")
    }

    fn part(area: Area) -> PhotoPart {
        part_of(&file(), area)
    }

    /// With everything it takes of the file.
    fn retouched_from(file: &Image, part: &PhotoPart, retouching: &Retouching) -> PhotoPart {
        let others = part.needed(retouching, MOST).into_iter().map(|area| (area, read(file, area))).collect();
        part.retouched(retouching, others).expect("all there is")
    }

    fn retouched(part: &PhotoPart, retouching: &Retouching) -> PhotoPart {
        retouched_from(&file(), part, retouching)
    }

    /// One in the part that shows what is far from it, one at its edge, one beside it that shows some of it.
    fn spots() -> [RetouchSpot; 3] {
        [
            spot([0.2778, 0.1778], 0.02, [0.5, 0.35]),
            spot([0.3667, 0.2778], 0.03, [0.1, 0.1]),
            spot([0.7778, 0.5556], 0.02, [-0.5, -0.36]),
        ]
    }

    const fn eye(at: [f64; 2]) -> RedEye {
        RedEye { at, radius: 0.03, least: 1.1 }
    }

    /// Each of these after each other one is as in the whole photo.
    fn assert_as_in_all_of(file: &Image, area: Area, states: &[Retouching]) {
        let plain = part_of(file, area);
        for before in states {
            let before = retouched_from(file, &plain, before);
            for after in states {
                let mut whole = file.clone();
                retouch(&mut whole, after);
                let drawn = retouched_from(file, &before, after).pixels(None, area);
                assert!(drawn == Some(read(&whole, area)), "{after:?}");
            }
        }
    }

    #[test]
    fn a_part_is_as_in_the_whole_photo_whatever_it_had_before() {
        let [within, edge, beside] = spots();
        // Each shows what the other one covers: the first a pupil, which is an eye there.
        let red = RetouchSpot { copies: true, ..spot([0.2778, 0.1778], 0.02, [0.0555, 0.0555]) };
        let dusty = RetouchSpot { copies: true, ..spot([0.3333, 0.2333], 0.02, [-0.0555, -0.0555]) };
        let states = [
            Retouching::default(),
            with_spots(&[within.clone(), beside.clone()]),
            Retouching {
                spots: vec![within, edge.clone(), beside.clone()],
                eyes: vec![eye([0.24, 0.2]), eye([0.37, 0.2])],
            },
            Retouching { spots: vec![beside, edge], eyes: vec![eye([0.37, 0.2])] },
            Retouching { spots: vec![red, dusty], eyes: vec![eye([0.2778, 0.1778])] },
        ];
        assert_as_in_all_of(&file(), AREA, &states);
        let plain = part(AREA);
        for state in &states[1..] {
            let pixels = |state| retouched(&plain, state).pixels(None, AREA);
            assert_ne!(pixels(state), plain.pixels(None, AREA));
            let spots = with_spots(&state.spots);
            assert_eq!(pixels(state) == pixels(&spots), state.eyes.is_empty());
        }
    }

    #[test]
    fn a_part_at_the_edges_of_a_photo_is_as_in_all_of_it_also_of_one_that_stands() {
        for size in [SIZE, (600, 900)] {
            let (width, height) = size;
            let dusty = wall(size, &[[2, 3], [width - 3, height - 2], [width / 2, 0]]);
            let file = glowing(dusty, &[[0, 20], [width, height - 30]]);
            let long = f64::from(width.max(height));
            let at = |x: u32, y: u32| [f64::from(x) / long, f64::from(y) / long];
            let states = [
                Retouching::default(),
                with_spots(&[spot(at(2, 3), 0.02, [0.3, 0.5]), spot(at(width / 2, 0), 0.03, [-0.2, 0.3])]),
                Retouching {
                    spots: vec![spot(at(width - 3, height - 2), 0.03, [-0.3, -0.4])],
                    eyes: vec![eye(at(0, 20)), eye(at(width, height - 30))],
                },
            ];
            let corners = [
                Area { left: 0, top: 0, right: width / 2, bottom: 60 },
                Area { left: width - 70, top: height - 90, right: width, bottom: height },
                Area::whole(size),
            ];
            for area in corners {
                assert_as_in_all_of(&file, area, &states);
            }
        }
    }

    #[test]
    fn only_what_it_does_not_have_is_to_be_read_and_in_few_areas() {
        let [within, edge, beside] = spots();
        let (plain, all) = (part(AREA), with_spots(&[within.clone(), edge, beside.clone()]));
        let needed = plain.needed(&all, MOST);
        assert!(!needed.is_empty() && needed.iter().all(|area| !plain.has(*area)));
        assert!(needed.iter().all(|area| u64::from(area.width()) * u64::from(area.height()) <= MOST), "{needed:?}");
        assert_eq!(plain.needed(&all, u64::MAX).len(), 1);
        assert!(plain.needed(&all, 0).len() > needed.len());
        assert!(plain.needed(&with_spots(&[beside]), MOST).is_empty(), "nothing of it is in the part");
        let whole = part(Area::whole(SIZE));
        assert_eq!(whole.needed(&all, MOST), []);
        let drawn = retouched(&plain, &all);
        assert!(drawn.needed(&all, MOST).is_empty(), "it is drawn");

        assert!(plain.retouched(&all, Vec::new()).is_none(), "what it shows is missing");
        let mut others: Vec<_> = needed.iter().map(|area| (*area, read(&file(), *area))).collect();
        others[0].1.pop();
        assert!(plain.retouched(&all, others).is_none(), "some of it is");
    }

    #[test]
    fn what_the_photo_cannot_have_is_not_drawn() {
        let plain = part(AREA);
        let [within, ..] = spots();
        let beyond = with_spots(&[within.clone(), spot([0.2, 0.8], 0.02, [0.1, -0.1])]);
        assert_eq!(plain.needed(&beyond, MOST), []);
        let same = retouched(&retouched(&plain, &with_spots(std::slice::from_ref(&within))), &beyond);
        assert_eq!(same.pixels(None, AREA), plain.pixels(None, AREA));
        let mut whole = file();
        retouch(&mut whole, &with_spots(std::slice::from_ref(&within)));
        assert_eq!(retouched(&same, &with_spots(&[within])).pixels(None, AREA), Some(read(&whole, AREA)));
    }

    #[test]
    fn it_is_refined_with_its_spots() {
        let amounts = Amounts { sharpness: 60.0, radius: 1.5, protection: 0.0, noise: 40.0, color_noise: 0.0 };
        let detail = Detail::new(&amounts, 1.0).expect("something to do");
        let some = with_spots(&spots());
        let mut whole = file();
        retouch(&mut whole, &some);
        let inner = Area { left: 240, top: 150, right: 270, bottom: 180 };
        let needed = refine::needed(&detail, inner, SIZE).expect("a part of it");
        let drawn = retouched(&part(needed), &some);
        refine::refine(&mut whole, &detail);
        assert_eq!(drawn.pixels(Some(&detail), inner), Some(read(&whole, inner)));
        assert!(drawn.pixels(Some(&detail), needed).is_none(), "there is not enough around it");
    }

    #[test]
    fn what_is_no_part_is_refused() {
        let pixels = |area| read(&file(), area);
        assert!(PhotoPart::new(pixels(AREA)[4..].to_vec(), AREA, SIZE).is_none());
        assert!(PhotoPart::new(pixels(AREA), AREA, (300, 600)).is_none());
        let nothing = Area { right: AREA.left, ..AREA };
        assert!(PhotoPart::new(Vec::new(), nothing, SIZE).is_none());
        let plain = part(AREA);
        assert!(plain.pixels(None, Area { left: 209, ..AREA }).is_none() && plain.pixels(None, nothing).is_none());
    }
}
