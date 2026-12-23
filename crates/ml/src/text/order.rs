//! The order in which lines are read.
//!
//! The lines of one direction belong together. Among them, columns of running text are read one after the other; all
//! else, such as a receipt with its prices far to the right, is read row by row.

use crate::photo::Point;

/// Lines whose directions differ by less than this, as the cosine, belong together: 20 degrees.
const SAME_WAY: f32 = 0.94;
/// From this many characters on a line is running text and not an entry of a table.
const RUNNING: usize = 25;
/// How many lines of running text make a column.
const COLUMN: usize = 2;
/// How much of the lower of two lines the other has to share to be in a row with it.
const SAME_ROW: f32 = 0.5;

/// What the order of a line depends on.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    /// The middle of the line, in pixels of the photo.
    pub middle: Point,
    /// Along the line, of unit length.
    pub along: Point,
    pub length: f32,
    pub height: f32,
    pub characters: usize,
}

/// An entry in the directions of the lines it is read with.
#[derive(Debug, Clone, Copy)]
struct Flat {
    index: usize,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    running: bool,
}

/// The indices of `entries` as they are read, each with whether it goes on in the row of the one before.
pub fn reading(entries: &[Entry]) -> Vec<(usize, bool)> {
    let mut order = Vec::with_capacity(entries.len());
    for group in directions(entries) {
        read(flattened(entries, &group), &mut order);
    }
    order
}

/// The entries of each direction, the one with the most text first.
fn directions(entries: &[Entry]) -> Vec<Vec<usize>> {
    let mut largest: Vec<usize> = (0..entries.len()).collect();
    largest.sort_by(|&a, &b| entries[b].length.total_cmp(&entries[a].length));
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for index in largest {
        let along = entries[index].along;
        let same = |group: &&mut Vec<usize>| {
            let first = entries[group[0]].along;
            first.x * along.x + first.y * along.y >= SAME_WAY
        };
        match groups.iter_mut().find(same) {
            Some(group) => group.push(index),
            None => groups.push(vec![index]),
        }
    }
    let text = |group: &[usize]| group.iter().map(|&index| entries[index].length).sum::<f32>();
    groups.sort_by(|a, b| text(b).total_cmp(&text(a)));
    groups
}

/// The entries of `group` turned so its lines lie flat.
fn flattened(entries: &[Entry], group: &[usize]) -> Vec<Flat> {
    // Longer lines know the direction better.
    let sum = group.iter().fold(Point { x: 0.0, y: 0.0 }, |sum, &index| {
        let Entry { along, length, .. } = entries[index];
        Point { x: sum.x + along.x * length, y: sum.y + along.y * length }
    });
    let length = sum.x.hypot(sum.y);
    let along = Point { x: sum.x / length, y: sum.y / length };
    group
        .iter()
        .map(|&index| {
            let Entry { middle, length, height, characters, .. } = entries[index];
            let (x, y) = (middle.x * along.x + middle.y * along.y, middle.y * along.x - middle.x * along.y);
            Flat {
                index,
                left: x - length / 2.0,
                right: x + length / 2.0,
                top: y - height / 2.0,
                bottom: y + height / 2.0,
                running: characters >= RUNNING,
            }
        })
        .collect()
}

/// Appends `entries` to `order` column by column, or part by part where a gap goes through all of them, down to rows.
fn read(entries: Vec<Flat>, order: &mut Vec<(usize, bool)>) {
    let mut open = vec![entries];
    while let Some(mut part) = open.pop() {
        if let Some(at) = gutter(&mut part) {
            let right = part.split_off(at);
            open.extend([right, part]);
        } else if let Some(at) = widest_gap(&mut part) {
            let below = part.split_off(at);
            open.extend([below, part]);
        } else {
            rows(part, order);
        }
    }
}

/// Sorts `part` from left to right and finds where the second of two columns begins.
fn gutter(part: &mut [Flat]) -> Option<usize> {
    part.sort_by(|a, b| a.left.total_cmp(&b.left));
    let whole = part.iter().filter(|entry| entry.running).count();
    let (mut end, mut running) = (f32::MIN, 0);
    for (at, entry) in part.iter().enumerate() {
        if entry.left > end && running >= COLUMN && whole - running >= COLUMN {
            return Some(at);
        }
        end = end.max(entry.right);
        running += usize::from(entry.running);
    }
    None
}

/// Sorts `part` from top to bottom and finds the entry below its widest empty stripe.
fn widest_gap(part: &mut [Flat]) -> Option<usize> {
    part.sort_by(|a, b| a.top.total_cmp(&b.top));
    let mut end = part.first()?.bottom;
    let mut widest = (0.0, None);
    for (at, entry) in part.iter().enumerate().skip(1) {
        let gap = entry.top - end;
        if gap > widest.0 {
            widest = (gap, Some(at));
        }
        end = end.max(entry.bottom);
    }
    widest.1
}

/// Appends the entries, which overlap each other from top to bottom, row by row.
fn rows(mut part: Vec<Flat>, order: &mut Vec<(usize, bool)>) {
    let middle = |entry: &Flat| f32::midpoint(entry.top, entry.bottom);
    part.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    let mut rows: Vec<Vec<Flat>> = Vec::new();
    for entry in part {
        let same = |other: &Flat| {
            let shared = entry.bottom.min(other.bottom) - entry.top.max(other.top);
            let beside = entry.left >= other.right || entry.right <= other.left;
            beside && shared >= SAME_ROW * (entry.bottom - entry.top).min(other.bottom - other.top)
        };
        match rows.last_mut() {
            Some(row) if row.iter().all(same) => row.push(entry),
            _ => rows.push(vec![entry]),
        }
    }
    for mut row in rows {
        row.sort_by(|a, b| a.left.total_cmp(&b.left));
        order.extend(row.iter().enumerate().map(|(at, entry)| (entry.index, at > 0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of that many characters, 10 wide each and 20 high, from `left` and `top` on.
    fn entry(left: f32, top: f32, characters: u8) -> Entry {
        let length = 10.0 * f32::from(characters);
        Entry {
            middle: Point { x: left + length / 2.0, y: top + 10.0 },
            along: Point { x: 1.0, y: 0.0 },
            length,
            height: 20.0,
            characters: characters.into(),
        }
    }

    /// The entries on a sheet turned clockwise by `degrees`.
    fn turned(entries: &[Entry], degrees: f32) -> Vec<Entry> {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let turn = |point: Point| Point { x: point.x * cos - point.y * sin, y: point.x * sin + point.y * cos };
        entries.iter().map(|entry| Entry { middle: turn(entry.middle), along: turn(entry.along), ..*entry }).collect()
    }

    #[test]
    fn a_receipt_is_read_row_by_row_however_it_lies() {
        // Two goods with their prices a little lower, and the sum.
        let receipt = [
            entry(400.0, 34.0, 4),
            entry(0.0, 30.0, 12),
            entry(0.0, 60.0, 30),
            entry(400.0, 5.0, 4),
            entry(0.0, 0.0, 14),
        ];
        let expected = [(4, false), (3, true), (1, false), (0, true), (2, false)];
        for degrees in [0.0, 15.0, -90.0, 180.0] {
            assert_eq!(reading(&turned(&receipt, degrees)), expected, "turned by {degrees}");
        }
    }

    #[test]
    fn columns_are_read_one_after_the_other_below_their_title() {
        let mut page = vec![entry(100.0, 0.0, 40)];
        for row in 0..3_u8 {
            page.push(entry(0.0, 60.0 + 25.0 * f32::from(row), 30));
            page.push(entry(320.0, 60.0 + 25.0 * f32::from(row), 28));
        }
        let order: Vec<usize> = reading(&page).into_iter().map(|(index, _)| index).collect();
        assert_eq!(order, [0, 1, 3, 5, 2, 4, 6]);
        assert!(reading(&page).iter().all(|&(_, goes_on)| !goes_on));
    }

    #[test]
    fn text_across_the_page_comes_after_the_rest() {
        let mut page = turned(&[entry(0.0, 0.0, 5)], -90.0);
        page.extend([entry(50.0, 0.0, 12), entry(50.0, 30.0, 12)]);
        assert_eq!(reading(&page), [(1, false), (2, false), (0, false)]);
    }

    #[test]
    fn touching_lines_of_a_slanted_page_keep_their_rows() {
        // The boxes overlap from top to bottom, so no gap parts them.
        let page = [entry(0.0, 12.0, 10), entry(150.0, 2.0, 10), entry(0.0, 0.0, 10), entry(150.0, 16.0, 10)];
        assert_eq!(reading(&page), [(2, false), (1, true), (0, false), (3, true)]);
    }

    #[test]
    fn nothing_and_a_single_line_are_in_order() {
        assert_eq!(reading(&[]), []);
        assert_eq!(reading(&[entry(5.0, 5.0, 3)]), [(0, false)]);
    }
}
