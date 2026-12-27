//! Parts of a photo that are drawn alone.

use elea_detail::{Amounts, Detail};

use crate::made::{ALL, NOTHING, Picture, grainy};

fn photo(size: (usize, usize)) -> Picture {
    Picture::new(size, |column, row| {
        let bright = if (column / 23 + row / 31) % 2 == 0 { 0.4 } else { 1.0 };
        let color = [210.0 - row as f64 / 3.0, 60.0 + column as f64 / 2.0, 90.0].map(|value| value * bright);
        grainy(color, 9.0, column, row)
    })
}

/// Draws a photo in tiles of this size, each from no more than it needs.
fn in_tiles(photo: &Picture, detail: &Detail, (across, down): (usize, usize)) -> Vec<[u16; 3]> {
    let mut drawn = vec![[0; 3]; photo.pixels.len()];
    for top in (0..photo.height).step_by(down) {
        for left in (0..photo.width).step_by(across) {
            let (right, bottom) = ((left + across).min(photo.width), (top + down).min(photo.height));
            let columns = detail.needed(left..right, photo.width);
            let rows = detail.needed(top..bottom, photo.height);
            let read: Vec<_> =
                rows.clone().flat_map(|row| &photo.pixels[row * photo.width..][columns.clone()]).copied().collect();
            let tile = detail.draw(&read, columns.len());
            for row in top..bottom {
                let from = (row - rows.start) * columns.len() + left - columns.start;
                drawn[row * photo.width + left..][..right - left].copy_from_slice(&tile[from..][..right - left]);
            }
        }
    }
    drawn
}

#[test]
fn a_part_is_the_same_as_in_the_whole() {
    let wide = Amounts { radius: 3.0, protection: 0.0, ..ALL };
    let ways = [
        (ALL, 1.0),
        (wide, 1.0),
        (ALL, 0.37),
        (Amounts { sharpness: 80.0, ..NOTHING }, 1.0),
        (Amounts { noise: 70.0, ..NOTHING }, 1.0),
        (Amounts { color_noise: 90.0, ..NOTHING }, 1.0),
    ];
    for (amounts, scale) in ways {
        let detail = Detail::new(&amounts, scale).expect("something to do");
        // Even and odd sides, and tiles that end shortly before the edge.
        for (size, tiles) in [((301, 215), (100, 71)), ((240, 256), (239, 64)), ((33, 400), (33, 37))] {
            let photo = photo(size);
            let whole = detail.draw(&photo.pixels, photo.width);
            assert!(in_tiles(&photo, &detail, tiles) == whole, "{amounts:?} at {scale} in {tiles:?} of {size:?}");
        }
    }
}

#[test]
fn a_part_needs_what_is_around_it_and_not_more() {
    let needed = |amounts, part| Detail::new(&amounts, 1.0).expect("something to do").needed(part, 5000);
    let sharp = Amounts { sharpness: 50.0, ..NOTHING };
    assert_eq!(needed(sharp, 1024..2048), 1008..2053);
    for part in [0..1, 1024..2048, 4990..5000] {
        let all = needed(ALL, part.clone());
        assert!(all.start % 16 == 0 && all.start <= part.start && part.end <= all.end && all.end <= 5000);
        assert!(all.len() <= part.len() + 2 * 80, "{all:?} for {part:?}");
    }
}
