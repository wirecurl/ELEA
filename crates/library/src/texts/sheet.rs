use std::ops::Range;

use elea_protocol::{AssetTextLine, PhotoPoint};

use super::links::{TextLink, links_in};

/// A point of a photo, both ways in parts of its width.
pub type Spot = (f64, f64);

/// A rectangle lying on a photo, however it is turned: its middle and its size in parts of the width of the photo, and
/// by how many degrees its long side is turned clockwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub turn: f64,
}

impl Strip {
    /// The one with these four corners, from its upper left one on clockwise, in parts of the width and the height of a
    /// photo that is `aspect` times as wide as it is high; `None` without an area.
    #[must_use]
    pub fn between(corners: &[PhotoPoint], aspect: f64) -> Option<Self> {
        let lie = Lie::of(corners.try_into().ok()?, aspect)?;
        Some(lie.strip(0.0, lie.width))
    }
}

/// A link in the text of a photo.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetLink {
    pub strip: Strip,
    pub text: String,
    /// A page over http or https, `mailto:` or `tel:`.
    pub address: String,
}

/// The text of a photo as it lies on it, and what of it is selected.
#[derive(Debug, Clone, Default)]
pub struct TextSheet {
    lines: Vec<Line>,
    /// Where selecting began and where it is; the same place selects nothing.
    selection: Option<(Place, Place)>,
}

#[derive(Debug, Clone)]
struct Line {
    /// In parts of the width and the height of the photo.
    corners: [PhotoPoint; 4],
    lie: Lie,
    words: Vec<Word>,
    links: Vec<TextLink>,
    /// Whether it goes on in the row of the line before.
    goes_on: bool,
}

#[derive(Debug, Clone)]
struct Word {
    text: String,
    /// Where it begins and ends along the line, in parts of that.
    start: f64,
    end: f64,
    is_found: bool,
    /// How far each UTF-16 unit of the text reaches, in any measure.
    reaches: Vec<f64>,
}

/// How a line lies on a photo, turned, slanted or mirrored: it begins at `start` and goes on in the direction `along`,
/// and `down` is where the feet of its letters are.
#[derive(Debug, Clone, Copy)]
struct Lie {
    start: Spot,
    along: Spot,
    down: Spot,
    width: f64,
    height: f64,
}

/// A place in the text: before a UTF-16 unit of a word, as Qt counts letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    line: usize,
    word: usize,
    offset: usize,
}

impl TextSheet {
    /// Lines without an area or without words, as a broken answer has them, are left out.
    #[must_use]
    pub fn new(lines: Vec<AssetTextLine>) -> Self {
        let lines = lines.into_iter().filter_map(|line| {
            let corners: [PhotoPoint; 4] = line.corners.try_into().ok()?;
            let lie = Lie::of(&corners, 1.0).filter(|_| !line.words.is_empty())?;
            let texts: Vec<&str> = line.words.iter().map(|word| word.text.as_str()).collect();
            let found = links_in(&texts);
            let words = line.words.into_iter().map(|word| Word {
                // Until they are measured, all letters are as wide.
                reaches: (1..=u32::try_from(word.text.encode_utf16().count()).unwrap_or(0)).map(f64::from).collect(),
                text: word.text,
                start: word.start,
                end: word.end.max(word.start),
                is_found: word.found,
            });
            Some(Line { corners, lie, words: words.collect(), links: found, goes_on: line.goes_on })
        });
        Self { lines: lines.collect(), selection: None }
    }

    /// Lays it on a photo that is `aspect` times as wide as it is high.
    pub fn lay_on(&mut self, aspect: f64) {
        for line in &mut self.lines {
            if let Some(lie) = Lie::of(&line.corners, aspect) {
                line.lie = lie;
            }
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Every word, to be measured.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().flat_map(|line| &line.words).map(|word| word.text.as_str())
    }

    /// Takes how far each UTF-16 unit of the word at that place in [`Self::words`] reaches, in any measure; one that is
    /// only part of a letter as far as the letter. Any other number of them is refused.
    pub fn measure(&mut self, word: usize, reaches: &[f64]) {
        let word = self.lines.iter_mut().flat_map(|line| &mut line.words).nth(word);
        if let Some(word) = word.filter(|word| word.reaches.len() == reaches.len()) {
            word.reaches = reaches.to_vec();
        }
    }

    #[must_use]
    pub fn lines(&self) -> Vec<Strip> {
        self.lines.iter().map(|line| line.lie.strip(0.0, line.lie.width)).collect()
    }

    /// The words that were looked for.
    #[must_use]
    pub fn found(&self) -> Vec<Strip> {
        let found = |line: &Line| -> Vec<Strip> {
            let found = line.words.iter().filter(|word| word.is_found);
            found.map(|word| line.lie.strip(line.left(word), line.right(word))).collect()
        };
        self.lines.iter().flat_map(found).collect()
    }

    #[must_use]
    pub fn links(&self) -> Vec<SheetLink> {
        let links = |line: &Line| -> Vec<SheetLink> {
            let link = |link: &TextLink| {
                let words = &line.words[link.words.clone()];
                let (first, last) = (words.first()?, words.last()?);
                Some(SheetLink {
                    strip: line.lie.strip(line.left(first), line.right(last)),
                    text: words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" "),
                    address: link.address.clone(),
                })
            };
            line.links.iter().filter_map(link).collect()
        };
        self.lines.iter().flat_map(links).collect()
    }

    /// Whether there is a word at `spot`, or closer to it than `slack`.
    #[must_use]
    pub fn is_on_word(&self, spot: Spot, slack: f64) -> bool {
        self.word_at(spot, slack).is_some()
    }

    /// Where the link at `spot`, or closer to it than `slack`, leads.
    #[must_use]
    pub fn link_at(&self, spot: Spot, slack: f64) -> Option<&str> {
        let place = self.word_at(spot, slack)?;
        let link = self.lines[place.line].links.iter().find(|link| link.words.contains(&place.word))?;
        Some(&link.address)
    }

    /// Selects from the letter nearest to `spot` on.
    pub fn begin(&mut self, spot: Spot) {
        self.selection = self.place_at(spot).map(|place| (place, place));
    }

    /// Selects from where the selection began to the letter nearest to `spot`.
    pub fn extend(&mut self, spot: Spot) {
        let Some(place) = self.place_at(spot) else { return };
        let anchor = self.selection.map_or(place, |(anchor, _)| anchor);
        self.selection = Some((anchor, place));
    }

    pub fn select_word(&mut self, spot: Spot) {
        self.selection = self.place_at(spot).map(|place| (Place { offset: 0, ..place }, self.end_of(place)));
    }

    /// Selects the row of the photo at `spot`, whose parts may stand far apart, such as a product and its price.
    pub fn select_row(&mut self, spot: Spot) {
        let Some(Place { line, .. }) = self.place_at(spot) else { return };
        let first = (0..=line).rev().find(|line| !self.lines[*line].goes_on).unwrap_or(0);
        let last = (line + 1..self.lines.len()).take_while(|line| self.lines[*line].goes_on).last().unwrap_or(line);
        self.selection = Some((Place { line: first, word: 0, offset: 0 }, self.end_of_line(last)));
    }

    pub fn select_all(&mut self) {
        self.selection = self.ends();
    }

    pub fn clear(&mut self) {
        self.selection = None;
    }

    /// What is selected of each line.
    #[must_use]
    pub fn selected(&self) -> Vec<Strip> {
        let Some((from, to)) = self.ordered() else { return Vec::new() };
        let part = |at: usize| {
            let line = &self.lines[at];
            let start = if at == from.line { line.along(from) } else { line.left(line.words.first()?) };
            let end = if at == to.line { line.along(to) } else { line.right(line.words.last()?) };
            (end > start).then(|| line.lie.strip(start, end))
        };
        (from.line..=to.line).filter_map(part).collect()
    }

    /// Empty when nothing is selected.
    #[must_use]
    pub fn selected_text(&self) -> String {
        self.ordered().map(|(from, to)| self.text_between(from, to)).unwrap_or_default()
    }

    #[must_use]
    pub fn whole_text(&self) -> String {
        self.ends().map(|(from, to)| self.text_between(from, to)).unwrap_or_default()
    }

    /// Where the selection begins and ends in the text; `None` when nothing is selected.
    fn ordered(&self) -> Option<(Place, Place)> {
        let ordered = self.selection.map(|(anchor, end)| (anchor.min(end), anchor.max(end)));
        // From the end of a word to the beginning of the next, there is nothing.
        ordered.filter(|(from, to)| !self.text_between(*from, *to).is_empty())
    }

    fn ends(&self) -> Option<(Place, Place)> {
        let last = self.lines.len().checked_sub(1)?;
        Some((Place { line: 0, word: 0, offset: 0 }, self.end_of_line(last)))
    }

    /// The end of the word `place` is in.
    fn end_of(&self, place: Place) -> Place {
        Place { offset: self.lines[place.line].words[place.word].reaches.len(), ..place }
    }

    fn end_of_line(&self, line: usize) -> Place {
        // No line is without words.
        self.end_of(Place { line, word: self.lines[line].words.len() - 1, offset: 0 })
    }

    /// The letter nearest to `spot`, so that a selection goes on where the pointer leaves the text.
    fn place_at(&self, spot: Spot) -> Option<Place> {
        let distances = self.lines.iter().map(|line| line.lie.distance_to(spot)).enumerate();
        let (at, _) = distances.min_by(|(_, one), (_, other)| one.total_cmp(other))?;
        let line = &self.lines[at];
        let x = line.lie.on_line(spot).0;
        // A crop may have cut away the words between two; from the middle of the gap on, the next one is nearer.
        let word = line
            .words
            .windows(2)
            .position(|pair| x < f64::midpoint(line.right(&pair[0]), line.left(&pair[1])))
            .unwrap_or(line.words.len() - 1);
        Some(Place { line: at, word, offset: line.offset_at(word, x) })
    }

    /// The beginning of the word at `spot`, or closer to it than `slack`.
    fn word_at(&self, spot: Spot, slack: f64) -> Option<Place> {
        let distances = self.lines.iter().map(|line| line.lie.distance_to(spot)).enumerate();
        let mut near: Vec<(usize, f64)> = distances.filter(|(_, distance)| *distance <= slack).collect();
        near.sort_by(|(_, one), (_, other)| one.total_cmp(other));
        near.into_iter().find_map(|(at, _)| {
            let line = &self.lines[at];
            let x = line.lie.on_line(spot).0;
            let beside = |word: &Word| (line.left(word) - x).max(x - line.right(word));
            let words = line.words.iter().map(beside).enumerate();
            let (word, beside) = words.min_by(|(_, one), (_, other)| one.total_cmp(other))?;
            (beside <= slack).then_some(Place { line: at, word, offset: 0 })
        })
    }

    /// The text between two places, with a line for each row of the photo.
    fn text_between(&self, from: Place, to: Place) -> String {
        let mut text = String::new();
        for (line, part) in self.lines.iter().enumerate().take(to.line + 1).skip(from.line) {
            for (word, Word { text: letters, reaches, .. }) in part.words.iter().enumerate() {
                let place = Place { line, word, offset: 0 };
                if (Place { offset: reaches.len(), ..place }) < from || place > to {
                    continue;
                }
                if !text.is_empty() {
                    text.push(if word > 0 || part.goes_on { ' ' } else { '\n' });
                }
                let start = if (line, word) == (from.line, from.word) { from.offset } else { 0 };
                let end = if (line, word) == (to.line, to.word) { to.offset } else { reaches.len() };
                text += &letters_in(letters, start..end);
            }
        }
        text.trim().to_owned()
    }
}

/// The part of a text its UTF-16 units in `range` are.
fn letters_in(text: &str, range: Range<usize>) -> String {
    let units: Vec<u16> = text.encode_utf16().skip(range.start).take(range.len()).collect();
    String::from_utf16_lossy(&units)
}

impl Line {
    fn left(&self, word: &Word) -> f64 {
        word.start * self.lie.width
    }

    fn right(&self, word: &Word) -> f64 {
        word.end * self.lie.width
    }

    /// How far along the line `place` is.
    fn along(&self, place: Place) -> f64 {
        let word = &self.words[place.word];
        let part = match (place.offset.checked_sub(1).and_then(|at| word.reaches.get(at)), word.reaches.last()) {
            (Some(reach), Some(total)) if *total > 0.0 => reach / total,
            _ => 0.0,
        };
        self.left(word) + (self.right(word) - self.left(word)) * part
    }

    /// The boundary between two letters of a word that is nearest to `x` along the line.
    fn offset_at(&self, word: usize, x: f64) -> usize {
        let word = &self.words[word];
        let (left, right) = (self.left(word), self.right(word));
        let total = word.reaches.last().copied().unwrap_or(0.0);
        let at = if right > left { (x - left) / (right - left) * total } else { 0.0 };
        let before = |offset: usize| offset.checked_sub(1).map_or(0.0, |at| word.reaches[at]);
        let is_passed = |offset: &usize| f64::midpoint(before(*offset), word.reaches[*offset]) <= at;
        let mut offset = (0..word.reaches.len()).take_while(is_passed).count();
        // Accents and the like take no room of their own, and are not to be left behind.
        while offset > 0 && word.reaches.get(offset).is_some_and(|reach| *reach <= before(offset)) {
            offset += 1;
        }
        offset
    }
}

impl Lie {
    /// `None` for a line without an area.
    fn of(corners: &[PhotoPoint; 4], aspect: f64) -> Option<Self> {
        let [start, end, _, below] = corners.map(|corner| (corner.x, corner.y / aspect));
        let along = (end.0 - start.0, end.1 - start.1);
        let down = (below.0 - start.0, below.1 - start.1);
        let (width, height) = (along.0.hypot(along.1), down.0.hypot(down.1));
        let area = along.0 * down.1 - along.1 * down.0;
        (area != 0.0 && area.is_finite()).then(|| Self {
            start,
            along: (along.0 / width, along.1 / width),
            down: (down.0 / height, down.1 / height),
            width,
            height,
        })
    }

    /// `spot` as the line sees it: along it and down from its upper edge.
    fn on_line(&self, spot: Spot) -> Spot {
        let (x, y) = (spot.0 - self.start.0, spot.1 - self.start.1);
        let (along, down) = (self.along, self.down);
        let determinant = along.0 * down.1 - along.1 * down.0;
        ((down.1 * x - down.0 * y) / determinant, (along.0 * y - along.1 * x) / determinant)
    }

    fn distance_to(&self, spot: Spot) -> f64 {
        let outside = |value: f64, length: f64| (-value).max(value - length).max(0.0);
        let (x, y) = self.on_line(spot);
        outside(x, self.width).hypot(outside(y, self.height))
    }

    /// The part between two places along the line.
    fn strip(&self, from: f64, to: f64) -> Strip {
        let (along, down) = (f64::midpoint(from, to), self.height / 2.0);
        Strip {
            x: self.start.0 + self.along.0 * along + self.down.0 * down,
            y: self.start.1 + self.along.1 * along + self.down.1 * down,
            width: to - from,
            height: self.height,
            turn: self.along.1.atan2(self.along.0).to_degrees(),
        }
    }
}

#[cfg(test)]
mod tests {
    use elea_protocol::AssetTextWord;

    use super::*;

    /// A line of words, each letter and each space as wide as the others; one in brackets was looked for.
    fn line(text: &str, corners: [Spot; 4]) -> AssetTextLine {
        let letters =
            |text: &str| f64::from(u32::try_from(text.trim_matches(['[', ']']).chars().count()).expect("few"));
        let total = text.split(' ').map(letters).sum::<f64>() + letters(&" ".repeat(text.matches(' ').count()));
        let mut at = 0.0;
        let words = text.split(' ').map(|word| {
            let start = at;
            at += letters(word) + 1.0;
            let text = word.trim_matches(['[', ']']).to_owned();
            AssetTextWord { text, start: start / total, end: (at - 1.0) / total, found: word.starts_with('[') }
        });
        AssetTextLine {
            words: words.collect(),
            corners: corners.map(|(x, y)| PhotoPoint { x, y }).to_vec(),
            goes_on: false,
        }
    }

    /// Upright, 0.1 high.
    fn upright(text: &str, left: f64, right: f64, top: f64) -> AssetTextLine {
        line(text, [(left, top), (right, top), (right, top + 0.1), (left, top + 0.1)])
    }

    /// Two rows, the first in two parts, on a photo twice as wide as high.
    fn receipt() -> TextSheet {
        let price = AssetTextLine { goes_on: true, ..upright("2,19", 0.8, 0.9, 0.1) };
        let mut sheet = TextSheet::new(vec![
            upright("[Hafer] Milch", 0.1, 0.65, 0.1),
            price,
            upright("Danke www.example.de", 0.1, 0.9, 0.5),
        ]);
        sheet.lay_on(2.0);
        sheet
    }

    fn assert_strip(strip: Strip, wanted: [f64; 5]) {
        let is = [strip.x, strip.y, strip.width, strip.height, strip.turn];
        assert!(is.iter().zip(wanted).all(|(is, wanted)| (is - wanted).abs() < 1e-9), "{strip:?} is not {wanted:?}");
    }

    #[test]
    fn selects_from_letter_to_letter_whichever_comes_first() {
        let mut sheet = receipt();
        sheet.begin((0.21, 0.07));
        assert_eq!(
            (sheet.selected_text(), sheet.selected()),
            (String::new(), Vec::new()),
            "a press alone selects nothing"
        );
        sheet.extend((0.46, 0.07));
        assert_eq!(sheet.selected_text(), "fer M");
        assert_strip(sheet.selected()[0], [0.325, 0.075, 0.25, 0.05, 0.0]);
        sheet.extend((0.1, 0.07));
        assert_eq!(sheet.selected_text(), "Ha", "back beyond where it began");
        // Below the text, the nearest line goes on.
        sheet.extend((0.31, 0.9));
        assert_eq!(sheet.selected_text(), "fer Milch 2,19\nDanke");
        assert_eq!(sheet.selected().len(), 3);
        sheet.clear();
        assert_eq!(sheet.selected_text(), "");
        sheet.extend((0.21, 0.07));
        assert_eq!(sheet.selected_text(), "", "nothing to go on from");
    }

    #[test]
    fn selects_words_rows_and_everything() {
        let mut sheet = receipt();
        sheet.select_word((0.5, 0.07));
        assert_eq!(sheet.selected_text(), "Milch");
        sheet.extend((0.85, 0.07));
        assert_eq!(sheet.selected_text(), "Milch 2,", "goes on from where the word begins");
        for x in [0.2, 0.85] {
            sheet.select_row((x, 0.07));
            assert_eq!(sheet.selected_text(), "Hafer Milch 2,19");
        }
        sheet.select_row((0.2, 0.27));
        assert_eq!(sheet.selected_text(), "Danke www.example.de");
        sheet.select_all();
        assert_eq!(sheet.selected_text(), "Hafer Milch 2,19\nDanke www.example.de");
        assert_eq!(sheet.selected_text(), sheet.whole_text());
    }

    #[test]
    fn between_two_words_there_is_nothing_to_select() {
        let mut sheet = receipt();
        sheet.begin((0.349, 0.07));
        sheet.extend((0.4, 0.07));
        assert_eq!((sheet.selected_text(), sheet.selected()), (String::new(), Vec::new()));
    }

    #[test]
    fn letters_are_where_they_were_measured() {
        let mut sheet = TextSheet::new(vec![upright("Wille", 0.0, 1.0, 0.0)]);
        sheet.measure(0, &[6.0, 7.0, 8.0, 9.0, 10.0]);
        sheet.begin((0.0, 0.05));
        sheet.extend((0.61, 0.05));
        assert_eq!(sheet.selected_text(), "W");
        assert_strip(sheet.selected()[0], [0.3, 0.05, 0.6, 0.1, 0.0]);
        // Of another word, so not taken.
        sheet.measure(0, &[1.0]);
        sheet.measure(1, &[1.0]);
        assert_eq!(sheet.selected_text(), "W");
    }

    #[test]
    fn no_letter_is_cut_in_two() {
        // An e with a combining accent, and one that is two UTF-16 units long.
        let mut sheet = TextSheet::new(vec![upright("e\u{301}👍a", 0.0, 1.0, 0.0)]);
        assert_eq!(sheet.words().collect::<Vec<_>>(), ["e\u{301}👍a"]);
        sheet.measure(0, &[1.0, 1.0, 2.0, 2.0, 3.0]);
        let mut selected = |to: f64| {
            sheet.begin((0.0, 0.05));
            sheet.extend((to, 0.05));
            sheet.selected_text()
        };
        assert_eq!(selected(0.3), "e\u{301}");
        assert_eq!(selected(0.6), "e\u{301}👍");
    }

    #[test]
    fn lies_as_the_photo_shows_it() {
        // Turned by a quarter, so it reads from the top down, on a photo twice as high as wide.
        let mut turned = TextSheet::new(vec![line("ab cd", [(0.5, 0.1), (0.5, 0.6), (0.4, 0.6), (0.4, 0.1)])]);
        turned.lay_on(0.5);
        assert_strip(turned.lines()[0], [0.45, 0.7, 1.0, 0.1, 90.0]);
        turned.select_word((0.45, 1.1));
        assert_eq!(turned.selected_text(), "cd");
        // Mirrored, it reads from the right to the left.
        let mut mirrored = TextSheet::new(vec![line("ab cd", [(0.9, 0.1), (0.4, 0.1), (0.4, 0.2), (0.9, 0.2)])]);
        mirrored.lay_on(1.0);
        mirrored.begin((0.9, 0.15));
        mirrored.extend((0.71, 0.15));
        assert_eq!(mirrored.selected_text(), "ab");
        assert_strip(mirrored.selected()[0], [0.8, 0.15, 0.2, 0.1, 180.0]);
        // The same selection on a photo of another shape.
        mirrored.lay_on(0.5);
        assert_eq!(mirrored.selected_text(), "ab");
        assert_strip(mirrored.selected()[0], [0.8, 0.3, 0.2, 0.2, 180.0]);
    }

    #[test]
    fn tells_what_is_under_the_pointer() {
        let sheet = receipt();
        assert!(sheet.is_on_word((0.2, 0.07), 0.0));
        assert!(!sheet.is_on_word((0.7, 0.07), 0.01), "between the product and its price");
        assert!(!sheet.is_on_word((0.2, 0.2), 0.01));
        assert!(sheet.is_on_word((0.2, 0.108), 0.01), "a little below");
        assert_eq!(sheet.link_at((0.6, 0.27), 0.0), Some("https://www.example.de/"));
        assert_eq!(sheet.link_at((0.2, 0.27), 0.0), None);
        assert_eq!(sheet.link_at((0.6, 0.4), 0.0), None);
        let [link] = &sheet.links()[..] else { panic!("one link") };
        assert_eq!((link.text.as_str(), link.address.as_str()), ("www.example.de", "https://www.example.de/"));
        assert_strip(link.strip, [0.62, 0.275, 0.56, 0.05, 0.0]);
        let [found] = sheet.found()[..] else { panic!("one word") };
        assert_strip(found, [0.225, 0.075, 0.25, 0.05, 0.0]);
    }

    #[test]
    fn a_selection_leaps_over_what_a_crop_cut_away() {
        let mut cut = upright("eins zwei drei", 0.0, 1.0, 0.0);
        cut.words.remove(1);
        let mut sheet = TextSheet::new(vec![cut]);
        sheet.begin((0.0, 0.05));
        sheet.extend((0.48, 0.05));
        assert_eq!(sheet.selected_text(), "eins");
        sheet.extend((0.85, 0.05));
        assert_eq!(sheet.selected_text(), "eins dr");
    }

    #[test]
    fn leaves_out_lines_nobody_could_place() {
        let mut short = upright("kurz", 0.0, 1.0, 0.0);
        short.corners.pop();
        let flat = line("flach", [(0.1, 0.1), (0.9, 0.1), (0.9, 0.1), (0.1, 0.1)]);
        let slanted = line("schief", [(0.0, 0.0), (0.5, 0.5), (0.7, 0.7), (0.2, 0.2)]);
        let bare = AssetTextLine { words: Vec::new(), ..upright("", 0.0, 1.0, 0.0) };
        let mut sheet = TextSheet::new(vec![short, flat, slanted, bare]);
        assert!(sheet.is_empty());
        sheet.begin((0.5, 0.5));
        sheet.extend((0.6, 0.5));
        sheet.select_word((0.5, 0.5));
        sheet.select_row((0.5, 0.5));
        sheet.select_all();
        assert_eq!((sheet.selected_text(), sheet.whole_text()), (String::new(), String::new()));
        assert_eq!((sheet.selected(), sheet.link_at((0.5, 0.5), 1.0)), (Vec::new(), None));
    }
}
