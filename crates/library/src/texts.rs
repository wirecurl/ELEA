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
    // Whether a line before in the same row still shows.
    let mut row_shows = false;
    let mut shown = Vec::new();
    for mut line in lines {
        line.corners = line.corners.into_iter().map(place).collect();
        let corners = line.corners.clone();
        line.words.retain(|word| is_within(&corners, f64::midpoint(word.start, word.end)));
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

/// Whether the point on the middle of a line that far along it is in the picture.
fn is_within(corners: &[PhotoPoint], along: f64) -> bool {
    let [start, end, below_end, below_start] = corners else { return false };
    let middle = |of: fn(&PhotoPoint) -> f64| {
        let (from, to) = (f64::midpoint(of(start), of(below_start)), f64::midpoint(of(end), of(below_end)));
        from + (to - from) * along
    };
    [middle(|point| point.x), middle(|point| point.y)].iter().all(|part| (0.0..=1.0).contains(part))
}
