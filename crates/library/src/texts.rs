//! What is written in photos, as an Elea server read it. It is asked for photo by photo and kept nowhere.

mod links;
mod sheet;

use elea_editing::{Picture, Settings};
use elea_protocol::{AssetTextLine, CropArea, PhotoEdit, PhotoPoint};

use crate::{Backend, Library, Result, elea_id};
pub use sheet::{SheetLink, Spot, Strip, TextSheet};

impl Library {
    /// The lines of text in a photo where it lies in the picture shown, or with `original` in the one before it was
    /// edited, with the words of the search text `find` marked. Empty where nobody read any: on Immich, in a photo
    /// others show through an album, and in the file that a photo edited elsewhere was taken as. Blocks; call it from
    /// a worker thread.
    pub fn text(&self, key: i64, find: &str, original: bool) -> Result<Vec<AssetTextLine>> {
        let Backend::Elea(client) = self.backend()? else { return Ok(Vec::new()) };
        if self.inner.store.seen_asset(key)?.is_some() {
            return Ok(Vec::new());
        }
        let photo = self.photo_source(key)?;
        if original && photo.untouched.is_some() {
            return Ok(Vec::new());
        }
        let picture = if original { Picture::File } else { photo.edits.picture() };
        // The server knows where the text is in its own picture and in the file.
        let of_file = matches!(picture, Picture::File | Picture::Made(_));
        let answer = self.inner.runtime.block_on(client.text(elea_id(&photo.id)?, find, of_file));
        let lines = self.inner.noting(&client, answer)?.lines;
        Ok(match picture {
            Picture::File | Picture::Drawn => lines,
            // Turned alone, it is nowhere else for another size.
            Picture::Turned(quarters) => shown_in(lines, &PhotoEdit::none().turned_by(quarters), (1, 1)),
            Picture::Made(settings) => {
                shown_in(lines, &Settings::geometry_of(Some(&settings)), photo.edits.file.unwrap_or((1, 1)))
            }
        })
    }
}

/// These lines of a picture of this size where an edit of it shows them, with the words left of them there, as the
/// server does it for a picture it drew.
fn shown_in(lines: Vec<AssetTextLine>, edit: &PhotoEdit, (width, height): (u32, u32)) -> Vec<AssetTextLine> {
    let place = |PhotoPoint { x, y }: PhotoPoint| {
        let CropArea { left, top, .. } =
            edit.place_of(CropArea { left: x, top: y, width: 0.0, height: 0.0 }, width, height);
        PhotoPoint { x: left, y: top }
    };
    let turned = edit.turned(width, height);
    let crop = edit.crop_of(turned.0, turned.1);
    let is_tilted = edit.tilt().is_some();
    // Whether a line before in the same row still shows.
    let mut row_shows = false;
    let mut shown = Vec::new();
    for mut line in lines {
        let in_file = std::mem::take(&mut line.corners);
        line.corners = in_file.iter().copied().map(place).collect();
        if is_tilted {
            // In perspective what is nearer takes more of its line.
            let along = |at: f64| {
                let spot = place(middle(&in_file, at)?);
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

    #[test]
    fn words_in_perspective_are_where_the_photo_shows_them() {
        let word = |start: f64, end: f64| AssetTextWord { text: "word".to_owned(), start, end, found: false };
        let corners = [(0.1, 0.4), (0.9, 0.4), (0.9, 0.5), (0.1, 0.5)].map(|(x, y)| PhotoPoint { x, y }).to_vec();
        let line = AssetTextLine { corners, words: vec![word(0.0, 0.5), word(0.5, 1.0)], goes_on: false };
        let edit = PhotoEdit {
            perspective: Some(Perspective { vertical: 0.0, horizontal: 80.0 }),
            crop: CropArea { left: 0.0, top: 0.1, width: 0.8, height: 0.8 },
            ..PhotoEdit::none()
        };
        let shown = shown_in(vec![line.clone()], &edit, (400, 300));
        let words = &shown[0].words;
        assert!(words[0].start.abs() < 1e-9 && (words[1].end - 1.0).abs() < 1e-9);
        assert!(words[0].end > 0.55 && (words[0].end - words[1].start).abs() < 1e-9, "the left half is larger");
        let there = edit.place_of(CropArea { left: 0.5, top: 0.45, width: 0.0, height: 0.0 }, 400, 300);
        let seam = middle(&shown[0].corners, words[0].end).expect("four corners");
        assert!((seam.x - there.left).hypot(seam.y - there.top) < 1e-3, "{seam:?} {there:?}");

        let turned = shown_in(vec![line.clone()], &PhotoEdit::none().turned_by(1), (400, 300));
        assert_eq!(turned[0].words, line.words, "elsewhere they stay as they are");
        let broken = AssetTextLine { corners: Vec::new(), ..line };
        assert_eq!(shown_in(vec![broken], &edit, (400, 300)), []);
    }
}
