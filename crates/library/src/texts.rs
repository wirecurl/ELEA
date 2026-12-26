//! What is written in photos and what their QR codes say, as an Elea server read it. It is asked for photo by photo and
//! kept nowhere.

mod links;
mod sheet;

use elea_editing::{Picture, Settings};
use elea_protocol::{AssetCode, AssetTextLine, CropArea, PhotoEdit, PhotoPoint};
use uuid::Uuid;

use crate::{Backend, Library, Result, elea_id};
pub use sheet::{SheetLink, Spot, Strip, TextSheet};

impl Library {
    /// The lines of text in a photo where it lies in the picture shown, or with `original` in the one before it was
    /// edited, with the words of the search text `find` marked. Empty where nobody read any: on Immich, in a photo
    /// others show through an album, and in the file that a photo edited elsewhere was taken as. Blocks; call it from
    /// a worker thread.
    pub fn text(&self, key: i64, find: &str, original: bool) -> Result<Vec<AssetTextLine>> {
        let Backend::Elea(client) = self.backend()? else { return Ok(Vec::new()) };
        let Some(Reading { id, of_file, moved }) = self.reading(key, original)? else { return Ok(Vec::new()) };
        let answer = self.inner.runtime.block_on(client.text(id, find, of_file));
        let lines = self.inner.noting(&client, answer)?.lines;
        Ok(match moved {
            None => lines,
            Some(moved) => shown_in(lines, &moved),
        })
    }

    /// The QR codes in a photo, as [`Library::text`] has its lines. The server is only asked about a photo it found one
    /// in. Blocks; call it from a worker thread.
    pub fn codes(&self, key: i64, original: bool) -> Result<Vec<AssetCode>> {
        let Backend::Elea(client) = self.backend()? else { return Ok(Vec::new()) };
        let Some(Reading { id, of_file, moved }) = self.reading(key, original)? else { return Ok(Vec::new()) };
        if !self.inner.store.shows_code(key)? {
            return Ok(Vec::new());
        }
        let answer = self.inner.runtime.block_on(client.codes(id, of_file));
        let codes = self.inner.noting(&client, answer)?.codes;
        Ok(match moved {
            None => codes,
            Some(moved) => codes_shown_in(codes, &moved),
        })
    }

    /// Where to ask what a photo says; `None` where nobody read any.
    fn reading(&self, key: i64, original: bool) -> Result<Option<Reading>> {
        if self.inner.store.seen_asset(key)?.is_some() {
            return Ok(None);
        }
        let photo = self.photo_source(key)?;
        if original && photo.untouched.is_some() {
            return Ok(None);
        }
        let picture = if original { Picture::File } else { photo.edits.picture() };
        // The server knows where everything is in its own picture and in the file.
        let of_file = matches!(picture, Picture::File | Picture::Made(_));
        let moved = match picture {
            Picture::File | Picture::Drawn => None,
            // Turned alone, it is nowhere else for another size.
            Picture::Turned(quarters) => Some(Moved { edit: PhotoEdit::none().turned_by(quarters), size: (1, 1) }),
            Picture::Made(settings) => {
                Some(Moved { edit: Settings::geometry_of(Some(&settings)), size: photo.edits.file.unwrap_or((1, 1)) })
            }
        };
        Ok(Some(Reading { id: elea_id(&photo.id)?, of_file, moved }))
    }
}

/// How to ask what a photo says.
struct Reading {
    id: Uuid,
    /// Whether to ask for the file instead of the picture the server drew.
    of_file: bool,
    /// What the picture shown is made of the one asked for, if not that one.
    moved: Option<Moved>,
}

/// An edit of a picture of this size.
struct Moved {
    edit: PhotoEdit,
    size: (u32, u32),
}

impl Moved {
    fn place(&self, PhotoPoint { x, y }: PhotoPoint) -> PhotoPoint {
        let (width, height) = self.size;
        let CropArea { left, top, .. } =
            self.edit.place_of(CropArea { left: x, top: y, width: 0.0, height: 0.0 }, width, height);
        PhotoPoint { x: left, y: top }
    }
}

/// These codes where an edit shows them, without those whose middle it cut away, as the server does it.
fn codes_shown_in(codes: Vec<AssetCode>, moved: &Moved) -> Vec<AssetCode> {
    let place = |mut code: AssetCode| {
        code.corners = code.corners.into_iter().map(|corner| moved.place(corner)).collect();
        code
    };
    let is_shown = |code: &AssetCode| middle(&code.corners, 0.5).is_some_and(is_within);
    codes.into_iter().map(place).filter(is_shown).collect()
}

/// These lines where an edit shows them, with the words left of them there, as the server does it for a picture it
/// drew.
fn shown_in(lines: Vec<AssetTextLine>, moved: &Moved) -> Vec<AssetTextLine> {
    let (width, height) = moved.edit.turned(moved.size.0, moved.size.1);
    let crop = moved.edit.crop_of(width, height);
    let is_tilted = moved.edit.tilt().is_some();
    // Whether a line before in the same row still shows.
    let mut row_shows = false;
    let mut shown = Vec::new();
    for mut line in lines {
        let in_file = std::mem::take(&mut line.corners);
        line.corners = in_file.iter().map(|&corner| moved.place(corner)).collect();
        if is_tilted {
            // In perspective what is nearer takes more of its line.
            let along = |at: f64| {
                let spot = moved.place(middle(&in_file, at)?);
                along(&line.corners, spot, (f64::from(crop.width), f64::from(crop.height)))
            };
            for word in &mut line.words {
                (word.start, word.end) = (along(word.start).unwrap_or(word.start), along(word.end).unwrap_or(word.end));
            }
        }
        let corners = &line.corners;
        line.words.retain(|word| middle(corners, f64::midpoint(word.start, word.end)).is_some_and(is_within));
        row_shows &= line.goes_on;
        if line.words.is_empty() {
            continue;
        }
        line.goes_on = row_shows;
        row_shows = true;
        shown.push(line);
    }
    shown
}

/// How far along the line at `corners` in a picture of this size what shows at `spot` is; `None` for a line without
/// length.
fn along(corners: &[PhotoPoint], spot: PhotoPoint, (width, height): (f64, f64)) -> Option<f64> {
    let (start, end) = (middle(corners, 0.0)?, middle(corners, 1.0)?);
    let from_start = |point: PhotoPoint| ((point.x - start.x) * width, (point.y - start.y) * height);
    let (whole, part) = (from_start(end), from_start(spot));
    let length = whole.0 * whole.0 + whole.1 * whole.1;
    (length > 0.0).then(|| ((whole.0 * part.0 + whole.1 * part.1) / length).clamp(0.0, 1.0))
}

/// The point on the middle of a line that far along it; `None` for a line without its four corners.
fn middle(corners: &[PhotoPoint], along: f64) -> Option<PhotoPoint> {
    let [start, end, below_end, below_start] = corners else { return None };
    let between = |of: fn(&PhotoPoint) -> f64| {
        let (from, to) = (f64::midpoint(of(start), of(below_start)), f64::midpoint(of(end), of(below_end)));
        from + (to - from) * along
    };
    Some(PhotoPoint { x: between(|point| point.x), y: between(|point| point.y) })
}

fn is_within(PhotoPoint { x, y }: PhotoPoint) -> bool {
    [x, y].iter().all(|part| (0.0..=1.0).contains(part))
}

#[cfg(test)]
mod tests {
    use elea_protocol::{AssetTextWord, Perspective};

    use super::*;

    const SIZE: (u32, u32) = (400, 300);

    fn tilted() -> PhotoEdit {
        PhotoEdit {
            perspective: Some(Perspective { vertical: 0.0, horizontal: 80.0 }),
            crop: CropArea { left: 0.0, top: 0.1, width: 0.8, height: 0.8 },
            ..PhotoEdit::none()
        }
    }

    #[test]
    fn words_in_perspective_are_where_the_photo_shows_them() {
        let word = |start: f64, end: f64| AssetTextWord { text: "word".to_owned(), start, end, found: false };
        let corners = [(0.1, 0.4), (0.9, 0.4), (0.9, 0.5), (0.1, 0.5)].map(|(x, y)| PhotoPoint { x, y }).to_vec();
        let line = AssetTextLine { corners, words: vec![word(0.0, 0.5), word(0.5, 1.0)], goes_on: false };
        let moved = Moved { edit: tilted(), size: SIZE };
        let shown = shown_in(vec![line.clone()], &moved);
        let words = &shown[0].words;
        assert!(words[0].start.abs() < 1e-9 && (words[1].end - 1.0).abs() < 1e-9);
        assert!(words[0].end > 0.55 && (words[0].end - words[1].start).abs() < 1e-9, "the left half is larger");
        let there = moved.place(PhotoPoint { x: 0.5, y: 0.45 });
        let seam = middle(&shown[0].corners, words[0].end).expect("four corners");
        assert!((seam.x - there.x).hypot(seam.y - there.y) < 1e-3, "{seam:?} {there:?}");

        let turned = shown_in(vec![line.clone()], &Moved { edit: PhotoEdit::none().turned_by(1), size: SIZE });
        assert_eq!(turned[0].words, line.words, "elsewhere they stay as they are");
        let broken = AssetTextLine { corners: Vec::new(), ..line };
        assert_eq!(shown_in(vec![broken], &moved), []);
    }

    #[test]
    fn a_code_in_perspective_is_where_the_photo_shows_it_unless_its_middle_is_cut_away() {
        let code = |left: f64| {
            let corners = [(left, 0.4), (left + 0.1, 0.4), (left + 0.1, 0.5), (left, 0.5)];
            AssetCode { text: "code".to_owned(), corners: corners.map(|(x, y)| PhotoPoint { x, y }).to_vec() }
        };
        let moved = Moved { edit: tilted(), size: SIZE };

        let shown = codes_shown_in(vec![code(0.2), code(0.9)], &moved);

        assert_eq!(shown.len(), 1, "the crop leaves out the other");
        let upright = (0.2, 0.4);
        let corner = shown[0].corners[0];
        assert!((corner.x - upright.0).hypot(corner.y - upright.1) > 0.01, "not where it is in the file");
        assert_eq!(corner, moved.place(PhotoPoint { x: upright.0, y: upright.1 }));
    }
}
