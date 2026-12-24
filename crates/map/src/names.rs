//! Chooses the names on the map and where they stand, so that pictures drawn apart fit together.
//!
//! A tile knows the places and small waters of all tiles around it. Their names may reach over its edge, so its
//! neighbour has to come to the same choice from what it knows. Where names meet, the higher one stays, but whether
//! that one stays depends on others in turn. A name whose fate depends on something further away than [`REACH`] is left
//! out, as the neighbour might not know of it. With no name longer than [`LONGEST`], everything a name over the edge
//! depends on is then known on both sides.
//!
//! Names along streets and rivers are known to one tile only and stay within it, giving way to the others.

use tiny_skia::Transform;

use crate::Language;
use crate::mvt::{BadTile, Feature, Kind, Layer, Shape, VectorTile};
use crate::style::{self, Ink, Name};
use crate::text::{Font, Fonts, Glyph, Run, Setting};
use crate::view::View;

/// How far around the tile places are known, in pixels: the tile's own length but for a rim, in which the ranks of small
/// places come out differently.
const KNOWN: f64 = 384.0;
const LONGEST: f64 = 150.0;
/// A name over the edge has its middle up to half of [`LONGEST`] beyond it, and one just too far away to be known
/// reaches as far back.
const REACH: f64 = KNOWN - LONGEST;
/// What stays free around a name.
const PADDING: f64 = 3.0;
/// Longer names are not for a map.
const MOST_LETTERS: usize = 100;
/// Beyond what a map has room for, in names of a tile, and in places that are tried for them.
const MOST_NAMES: usize = 4000;
const MOST_TRIES: u32 = 100_000;
/// Between two mentions of the same street or river.
const REPEAT: f64 = 320.0;
/// The tiles rank some forty countries the same. Where not all of them fit, the most populous come first.
const LARGE_COUNTRIES: [&str; 24] = [
    "IN", "CN", "US", "ID", "PK", "NG", "BR", "RU", "MX", "JP", "EG", "CD", "TR", "DE", "FR", "GB", "ZA", "IT", "ES",
    "AR", "CA", "AU", "SA", "PL",
];
const LINE_HEIGHT: f64 = 1.15;

/// A name in its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    order: Order,
    bounds: Area,
    /// What it covers: all of its bounds, or its letters along a line.
    areas: Vec<Area>,
    pub letters: Vec<Letter>,
    pub setting: Setting,
    pub ink: Ink,
    /// The dot of a place: its middle and its radius.
    pub dot: Option<([f64; 2], f64)>,
}

/// A letter on the map: `turn` is the cosine and the sine of its angle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letter {
    pub glyph: Glyph,
    at: [f64; 2],
    turn: [f64; 2],
}

impl Letter {
    /// Where the letter is in a picture of `view`.
    pub fn place(&self, view: &View) -> Transform {
        let [x, y] = view.place(self.at);
        let [cos, sin] = self.turn.map(|part| crate::to_f32(part) * view.density());
        Transform::from_row(cos, sin, -sin, cos, x, y)
    }
}

/// Which name stays where two meet: the lesser one. It is the same whichever tile it was read from.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
struct Order {
    tier: u8,
    rank: i64,
    text: String,
    at: [f64; 2],
}

/// In pixels of the world at the zoom level, which doubles hold exactly.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    min: [f64; 2],
    max: [f64; 2],
}

impl Area {
    fn around(at: [f64; 2], half: [f64; 2]) -> Self {
        Self { min: [at[0] - half[0], at[1] - half[1]], max: [at[0] + half[0], at[1] + half[1]] }
    }

    fn meets(&self, other: &Self) -> bool {
        (0..2).all(|axis| self.min[axis] < other.max[axis] && other.min[axis] < self.max[axis])
    }

    fn holds(&self, other: &Self) -> bool {
        (0..2).all(|axis| self.min[axis] <= other.min[axis] && other.max[axis] <= self.max[axis])
    }

    fn with(&self, other: &Self) -> Self {
        Self {
            min: [self.min[0].min(other.min[0]), self.min[1].min(other.min[1])],
            max: [self.max[0].max(other.max[0]), self.max[1].max(other.max[1])],
        }
    }

    fn middle(&self) -> [f64; 2] {
        [f64::midpoint(self.min[0], self.max[0]), f64::midpoint(self.min[1], self.max[1])]
    }
}

impl Label {
    fn new(
        order: Order,
        areas: Vec<Area>,
        letters: Vec<Letter>,
        setting: Setting,
        ink: Ink,
        dot: Option<([f64; 2], f64)>,
    ) -> Option<Self> {
        let bounds = areas.iter().copied().reduce(|all, area| all.with(&area))?;
        Some(Self { order, bounds, areas, letters, setting, ink, dot })
    }

    fn meets(&self, other: &Self) -> bool {
        self.bounds.meets(&other.bounds)
            && self.areas.iter().any(|area| other.areas.iter().any(|others| area.meets(others)))
    }

    fn is_short(&self) -> bool {
        (0..2).all(|axis| self.bounds.max[axis] - self.bounds.min[axis] <= LONGEST)
    }
}

/// The names of `tile` that show in `view`, in no order that matters.
pub fn choose(
    tile: &VectorTile<'_>,
    view: &View,
    language: Language,
    fonts: &Fonts,
    shape: &mut Shape,
) -> Result<Vec<Label>, BadTile> {
    let mut finder = Finder { view, language, fonts, shared: Vec::new(), own: Vec::new(), tries: 0 };
    if let Some(places) = tile.layer("place") {
        finder.places(places, shape)?;
    }
    for (name, is_shared) in [("water_name", true), ("waterway", false)] {
        if let Some(waters) = tile.layer(name) {
            finder.waters(waters, is_shared, shape)?;
        }
    }
    if let Some(streets) = tile.layer("transportation_name") {
        finder.streets(streets, shape)?;
    }
    let mut chosen = settle(finder.shared);
    add_own(&mut chosen, finder.own);
    let shown = view.area();
    let shown = Area { min: shown.0, max: shown.1 };
    chosen.retain(|label| label.bounds.meets(&shown));
    Ok(chosen)
}

/// The names that stay of those that neighbours know too.
fn settle(mut labels: Vec<Label>) -> Vec<Label> {
    labels.sort_by(|one, other| one.order.partial_cmp(&other.order).unwrap_or(std::cmp::Ordering::Equal));
    // The copies of a place that wrap around the world lie apart, others are the same place twice.
    labels.dedup_by(|one, other| one.order == other.order);
    // Whether each stays and the area on which that depends.
    let mut fates: Vec<(bool, Area)> = Vec::with_capacity(labels.len());
    for label in &labels {
        let reach = Area::around(label.bounds.middle(), [REACH; 2]);
        let mut depends_on = label.bounds;
        let mut stays = true;
        for (higher, (higher_stays, area)) in labels.iter().zip(&fates) {
            if !label.meets(higher) {
                continue;
            }
            depends_on = depends_on.with(area);
            if *higher_stays || !reach.holds(&depends_on) {
                stays = false;
                break;
            }
        }
        fates.push((stays, depends_on));
    }
    let mut fates = fates.into_iter();
    labels.retain(|_| fates.next().is_some_and(|(stays, _)| stays));
    labels
}

/// Adds the names only this tile knows where there is room.
fn add_own(chosen: &mut Vec<Label>, mut own: Vec<Label>) {
    own.sort_by(|one, other| one.order.partial_cmp(&other.order).unwrap_or(std::cmp::Ordering::Equal));
    for label in own {
        let middle = label.bounds.middle();
        let is_free = chosen.iter().all(|other| {
            let [x, y] = other.bounds.middle();
            let is_repeated = other.order.text == label.order.text && (x - middle[0]).hypot(y - middle[1]) < REPEAT;
            !is_repeated && !label.meets(other)
        });
        if is_free {
            chosen.push(label);
        }
    }
}

struct Finder<'a> {
    view: &'a View,
    language: Language,
    fonts: &'a Fonts,
    /// The names that neighbours know too, and those only this tile knows.
    shared: Vec<Label>,
    own: Vec<Label>,
    tries: u32,
}

impl Finder<'_> {
    fn places(&mut self, layer: &Layer<'_>, shape: &mut Shape) -> Result<(), BadTile> {
        for feature in layer.features().filter(|feature| feature.kind == Kind::Point) {
            let Some(class) = layer.text(feature, "class") else { continue };
            let mut rank = layer.number(feature, "rank").unwrap_or(i64::MAX);
            let is_capital = layer.number(feature, "capital") == Some(2);
            let Some(name) = Name::of_place(class, rank, is_capital, self.view.zoom()) else { continue };
            let Some(text) = self.name(layer, feature) else { continue };
            let country = layer.text(feature, "iso_a2").filter(|_| class == "country");
            if let Some(size) = LARGE_COUNTRIES.iter().position(|&large| Some(large) == country) {
                rank = i64::try_from(size).unwrap_or(rank) - 100;
            }
            shape.read(layer, feature)?;
            let Some(&point) = shape.parts().flatten().next() else { continue };
            for at in self.view.copies(layer.extent(), point) {
                self.share(name, rank, &text, at);
            }
        }
        Ok(())
    }

    fn waters(&mut self, layer: &Layer<'_>, is_shared: bool, shape: &mut Shape) -> Result<(), BadTile> {
        let zoom = self.view.zoom();
        for feature in layer.features() {
            let class = layer.text(feature, "class").unwrap_or_default();
            let least = match class {
                "ocean" => 1,
                "sea" => 3,
                "river" => 10,
                "canal" => 13,
                "stream" => 14,
                // At a point they are ponds and fountains.
                "lake" if feature.kind == Kind::Point => 16,
                _ => 5,
            };
            if zoom < least || layer.text(feature, "brunnel") == Some("tunnel") {
                continue;
            }
            let Some(text) = self.name(layer, feature) else { continue };
            shape.read(layer, feature)?;
            let name = Name {
                tier: 9,
                font: Font::Italic,
                ink: Ink::Water,
                size: if zoom < 4 { 11.0 } else { 12.5 },
                spacing: 0.08,
                capitals: false,
                dot: None,
            };
            if feature.kind == Kind::Point {
                let Some(&point) = shape.parts().flatten().next() else { continue };
                for at in self.view.copies(layer.extent(), point) {
                    self.share(name, 0, &text, at);
                }
                continue;
            }
            for part in shape.parts() {
                let is_shared = is_shared && is_known_whole(part, layer.extent());
                self.along(name, 0, &text, &self.line(layer, part), is_shared);
            }
        }
        Ok(())
    }

    fn streets(&mut self, layer: &Layer<'_>, shape: &mut Shape) -> Result<(), BadTile> {
        let zoom = self.view.zoom();
        for feature in layer.features().filter(|feature| feature.kind == Kind::Line) {
            let class = layer.text(feature, "class").unwrap_or_default();
            let (rank, least) = match class {
                "motorway" | "trunk" | "primary" => (0, 13),
                "secondary" => (1, 13),
                "tertiary" => (2, 14),
                "minor" | "service" | "busway" => (3, 15),
                "path" | "track" => (4, 16),
                _ => continue,
            };
            if zoom < least {
                continue;
            }
            let Some(text) = self.name(layer, feature) else { continue };
            shape.read(layer, feature)?;
            let name = Name {
                tier: 10,
                font: Font::Regular,
                ink: Ink::Soft,
                size: style::grown(1.0, &[(13.0, 11.0), (17.0, 13.0)], f32::from(zoom)),
                spacing: 0.02,
                capitals: false,
                dot: None,
            };
            for part in shape.parts() {
                let line = self.line(layer, part);
                // Among streets alike the longer one comes first.
                let shortness = 999 - i64::from(crate::to_u16(line.length() / 20.0)).min(999);
                self.along(name, rank * 1000 + shortness, &text, &line, false);
            }
        }
        Ok(())
    }

    /// The name of a feature in the language of the map, or else in Latin letters.
    fn name(&self, layer: &Layer<'_>, feature: &Feature<'_>) -> Option<String> {
        let own = match self.language {
            Language::German => "name:de",
            Language::English => "name:en",
        };
        let name = [own, "name:latin", "name"]
            .into_iter()
            .filter_map(|key| layer.text(feature, key))
            .map(str::trim)
            .find(|name| !name.is_empty())?;
        (name.chars().count() <= MOST_LETTERS).then(|| name.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    fn line(&self, layer: &Layer<'_>, part: &[[i32; 2]]) -> Line {
        Line::new(part.iter().map(|&point| self.view.in_world(layer.extent(), point)))
    }

    /// Whether one more place may be tried for a name.
    fn may_try(&mut self) -> bool {
        self.tries += 1;
        self.tries <= MOST_TRIES && self.shared.len() < MOST_NAMES && self.own.len() < MOST_NAMES
    }

    /// Adds a name at a point in upright lines, unless it is too long or has letters the font lacks.
    fn share(&mut self, name: Name, rank: i64, text: &str, at: [f64; 2]) {
        if !self.may_try() {
            return;
        }
        let shown = if name.capitals { text.to_uppercase() } else { text.to_owned() };
        let setting = setting(name);
        let Some(lines) = lines(self.fonts, &shown, setting) else { return };
        let size = setting.size;
        let width = lines.iter().map(|line| line.width).fold(0.0, f64::max);
        let step = (LINE_HEIGHT * size).round();
        let height = lines.iter().skip(1).fold(size, |height, _| height + step);
        let dot = name.dot.map(f64::from);
        let (top, bottom) = match dot {
            Some(radius) => (at[1] - radius - 1.0 - height, at[1] + radius),
            None => (at[1] - height / 2.0, at[1] + height / 2.0),
        };
        let mut letters = Vec::new();
        // Whole pixels keep the letters sharp.
        let mut baseline = (top + 0.84 * size).round();
        for line in lines {
            let start = (at[0] - line.width / 2.0).round();
            letters.extend(line.glyphs.into_iter().map(|glyph| Letter {
                glyph,
                at: [start + glyph.x, baseline],
                turn: [1.0, 0.0],
            }));
            baseline += step;
        }
        let area = Area {
            min: [at[0] - width / 2.0 - PADDING, top - PADDING],
            max: [at[0] + width / 2.0 + PADDING, bottom + PADDING],
        };
        let order = Order { tier: name.tier, rank, text: text.to_owned(), at };
        let dot = dot.map(|radius| (at, radius));
        let label = Label::new(order, vec![area], letters, setting, name.ink, dot);
        self.shared.extend(label.filter(Label::is_short));
    }

    /// Adds a name along a line: once in its middle if neighbours know it too, or else wherever it fits the tile.
    fn along(&mut self, name: Name, rank: i64, text: &str, line: &Line, is_shared: bool) {
        if !self.may_try() {
            return;
        }
        let setting = setting(name);
        let Some(run) = self.fonts.set(text, setting) else { return };
        let set = |middle| {
            let (areas, letters) = line.set(&run, setting, middle)?;
            let order = Order { tier: name.tier, rank, text: text.to_owned(), at: areas.first()?.middle() };
            Label::new(order, areas, letters, setting, name.ink, None)
        };
        if is_shared {
            let label = [0.5, 0.35, 0.65].into_iter().find_map(|share| set(share * line.length()));
            self.shared.extend(label.filter(Label::is_short));
            return;
        }
        let tile = self.view.tile_area();
        let tile = Area { min: tile.0, max: tile.1 };
        let half = run.width / 2.0;
        let mut middle = half;
        while middle + half <= line.length() && self.may_try() {
            match set(middle).filter(|label| tile.holds(&label.bounds)) {
                Some(label) => {
                    self.own.push(label);
                    middle += REPEAT;
                }
                None => middle += half.max(setting.size),
            }
        }
    }
}

fn setting(name: Name) -> Setting {
    let size = f64::from(name.size);
    Setting { font: name.font, size, spacing: size * f64::from(name.spacing) }
}

/// Whether every tile that the line touches knows all of it: it is shorter than the known surroundings of a tile and
/// was not cut off at their end.
fn is_known_whole(part: &[[i32; 2]], extent: u32) -> bool {
    let Ok(extent) = i32::try_from(extent) else { return false };
    (0..2).all(|axis| {
        let values = || part.iter().map(|point| point[axis]);
        let (Some(min), Some(max)) = (values().min(), values().max()) else { return false };
        min > -extent && max < 2 * extent && max - min < extent * 7 / 8
    })
}

/// The text in as few lines as it takes to be neither long nor ragged, or nothing when it cannot be set.
fn lines(fonts: &Fonts, text: &str, setting: Setting) -> Option<Vec<Run>> {
    // Long words may only be divided after a hyphen.
    let words: Vec<&str> = text.split(' ').flat_map(|word| word.split_inclusive('-')).collect();
    let whole = fonts.set(text, setting)?;
    let widest = (setting.size * 8.0).min(LONGEST - 2.0 * PADDING);
    if whole.width <= widest || words.len() == 1 {
        return Some(vec![whole]);
    }
    let count = (whole.width / widest).ceil();
    let target = whole.width / count;
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut set = None;
    for word in words {
        let longer =
            if line.is_empty() || line.ends_with('-') { format!("{line}{word}") } else { format!("{line} {word}") };
        let run = fonts.set(&longer, setting)?;
        let before: Option<Run> = set.take();
        match before {
            // The word goes where the line comes out closer to its share.
            Some(before) if run.width - target > target - before.width => {
                lines.push(before);
                word.clone_into(&mut line);
                set = Some(fonts.set(word, setting)?);
            }
            _ => {
                line = longer;
                set = Some(run);
            }
        }
    }
    lines.extend(set);
    Some(lines)
}

/// A line on the map, in pixels.
struct Line {
    points: Vec<[f64; 2]>,
    /// How far each point is along the line.
    lengths: Vec<f64>,
}

impl Line {
    fn new(points: impl Iterator<Item = [f64; 2]>) -> Self {
        let mut line = Self { points: Vec::new(), lengths: Vec::new() };
        for point in points {
            let length = match (line.points.last(), line.lengths.last()) {
                (Some(last), Some(length)) => length + (point[0] - last[0]).hypot(point[1] - last[1]),
                _ => 0.0,
            };
            line.points.push(point);
            line.lengths.push(length);
        }
        line
    }

    fn length(&self) -> f64 {
        self.lengths.last().copied().unwrap_or(0.0)
    }

    fn at(&self, along: f64) -> [f64; 2] {
        let next = self.lengths.partition_point(|&length| length < along).clamp(1, self.points.len() - 1);
        let (from, to) = (self.points[next - 1], self.points[next]);
        let step = self.lengths[next] - self.lengths[next - 1];
        let share = if step > 0.0 { ((along - self.lengths[next - 1]) / step).min(1.0) } else { 0.0 };
        [from[0] + (to[0] - from[0]) * share, from[1] + (to[1] - from[1]) * share]
    }

    /// The piece around `middle` without the small bends in it, on which letters would stumble.
    fn smooth(&self, middle: f64, length: f64, size: f64) -> Self {
        /// How far apart the points of the piece are, and how many of the line on each side one is the mean of.
        const STEP: f64 = 4.0;
        const AROUND: i32 = 3;

        let steps = (length / STEP).ceil();
        let count = std::iter::successors(Some(0.0), |step| Some(step + 1.0)).take_while(|&step| step <= steps);
        Self::new(count.map(|step| {
            let at = middle - length / 2.0 + length * step / steps;
            let sum = (-AROUND..=AROUND).fold([0.0; 2], |sum, side| {
                let point = self.at((at + f64::from(side) / f64::from(AROUND) * size).clamp(0.0, self.length()));
                [sum[0] + point[0], sum[1] + point[1]]
            });
            sum.map(|sum| sum / f64::from(2 * AROUND + 1))
        }))
    }

    /// The text with its middle at `middle` along the line, unless the line bends too much there.
    fn set(&self, run: &Run, setting: Setting, middle: f64) -> Option<(Vec<Area>, Vec<Letter>)> {
        /// The most two letters next to each other turn, and all of them together, in radians.
        const BEND: f64 = 0.35;
        const TURN: f64 = 1.2;

        let half = run.width / 2.0;
        if self.points.len() < 2 || run.width <= 0.0 || middle < half || middle + half > self.length() {
            return None;
        }
        let piece = self.smooth(middle, run.width + 2.0 * setting.size, setting.size);
        // Smooth it is shorter.
        let start = (piece.length() - run.width) / 2.0;
        if start < 0.0 {
            return None;
        }
        // Text reads from left to right.
        let is_backwards = piece.at(start + run.width)[0] < piece.at(start)[0];
        let along = |x: f64| piece.at(if is_backwards { start + run.width - x } else { start + x });
        let mut areas = Vec::with_capacity(run.glyphs.len());
        let mut letters = Vec::with_capacity(run.glyphs.len());
        let (mut last, mut total) = (None, 0.0);
        for glyph in &run.glyphs {
            let half = glyph.advance / 2.0;
            let at = along(glyph.x + half);
            let (from, to) = (along(glyph.x + half - setting.size / 2.0), along(glyph.x + half + setting.size / 2.0));
            let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
            let length = dx.hypot(dy);
            if length <= 0.0 {
                return None;
            }
            let turn = [dx / length, dy / length];
            if let Some([cos, sin]) = last.replace(turn) {
                let bend: f64 = f64::atan2(cos * turn[1] - sin * turn[0], cos * turn[0] + sin * turn[1]);
                total += bend;
                if bend.abs() > BEND || total.abs() > TURN {
                    return None;
                }
            }
            // The line runs through the middle of the small letters.
            let drop = setting.size * 0.3;
            letters.push(Letter {
                glyph: *glyph,
                at: [at[0] - turn[0] * half - turn[1] * drop, at[1] - turn[1] * half + turn[0] * drop],
                turn,
            });
            areas.push(Area::around(at, [setting.size * 0.6 + PADDING; 2]));
        }
        Some((areas, letters))
    }
}

#[cfg(test)]
mod tests {
    use super::{Label, choose};
    use crate::mvt::{Kind, Shape, VectorTile};
    use crate::testing::{Dice, LAKES, LAKES_AT, LayerWriter, Tag};
    use crate::text::Fonts;
    use crate::view::View;
    use crate::{Block, LAYERS, Language, Tile};

    /// The names of the block that begins with this tile of the vector tile `bytes`.
    fn names(bytes: &[u8], z: u8, x: u32, y: u32, language: Language) -> Vec<Label> {
        let view = View::new(Block::of(Tile::new(z, x, y).expect("a tile")), 1.0);
        let tile = VectorTile::read(bytes, &LAYERS).expect("a vector tile");
        let mut names = choose(&tile, &view, language, &Fonts::new(), &mut Shape::default()).expect("names");
        names.sort_by(|one, other| one.order.partial_cmp(&other.order).expect("an order"));
        names
    }

    fn texts(labels: &[Label]) -> Vec<&str> {
        labels.iter().map(|label| label.order.text.as_str()).collect()
    }

    /// Asserts that every name over the edge between two blocks is in both, and returns how many there are.
    fn assert_fit(one: (&[Label], [f64; 2]), other: (&[Label], [f64; 2]), side: f64) -> usize {
        let shows = |label: &Label, at: [f64; 2]| {
            (0..2).all(|axis| label.bounds.min[axis] < at[axis] + side && label.bounds.max[axis] > at[axis])
        };
        let over_edge =
            |labels: &[Label], at| labels.iter().filter(|label| shows(label, at)).cloned().collect::<Vec<_>>();
        let (from_one, from_other) = (over_edge(one.0, other.1), over_edge(other.0, one.1));
        assert_eq!(from_one, from_other);
        from_one.len()
    }

    #[test]
    fn names_over_the_edges_of_real_tiles_are_the_same_on_both_sides() {
        for language in [Language::German, Language::English] {
            let blocks: Vec<_> = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .into_iter()
                .map(|(column, row): (u32, u32)| {
                    let (x, y) = (LAKES_AT[0] + column, LAKES_AT[1] + row);
                    let bytes = LAKES[usize::try_from(row).expect("small")][usize::try_from(column).expect("small")];
                    (names(bytes, 8, 2 * x, 2 * y, language), [x, y].map(|at| f64::from(at) * 512.0))
                })
                .collect();

            let mut over_edges = 0;
            for (index, one) in blocks.iter().enumerate() {
                for other in &blocks[index + 1..] {
                    over_edges += assert_fit((&one.0, one.1), (&other.0, other.1), 512.0);
                }
            }
            assert!(over_edges >= 3, "{over_edges}");
        }
    }

    #[test]
    fn names_over_the_edges_of_crowded_tiles_are_the_same_on_both_sides() {
        let (mut over_edges, mut all) = (0, 0);
        for seed in 0..4 {
            // Places of a part of the world that is four tiles long, of which the middle two by two are drawn.
            let mut dice = Dice(seed);
            let places: Vec<_> = (0..900)
                .map(|index| {
                    let at = [dice.below(4 * 4096), dice.below(4 * 4096)].map(|at| i32::try_from(at).expect("small"));
                    let class =
                        ["city", "town", "village", "suburb", "hamlet"][usize::try_from(dice.below(5)).expect("small")];
                    let name = "Long Names Cross More Edges Than Short Ones"
                        .chars()
                        .take(usize::try_from(3 + dice.below(40)).expect("small"))
                        .collect::<String>();
                    (at, class, format!("{name}{index}"), u64::from(dice.below(20)))
                })
                .collect();
            let block = |column: i32, row: i32| {
                let mut layer = LayerWriter::default();
                for (at, class, name, rank) in &places {
                    let at = [at[0] - (column + 1) * 4096, at[1] - (row + 1) * 4096];
                    if at.iter().all(|at| (-4096..=8192).contains(at)) {
                        let tags =
                            [("class", (*class).into()), ("name", name.as_str().into()), ("rank", Tag::Number(*rank))];
                        layer.add(Kind::Point, &tags, &[&[at]]);
                    }
                }
                let (x, y) = (3000 + column.cast_unsigned(), 2000 + row.cast_unsigned());
                (
                    names(&layer.finish("place"), 14, 2 * x, 2 * y, Language::English),
                    [x, y].map(|at| f64::from(at) * 512.0),
                )
            };
            let blocks = [block(0, 0), block(1, 0), block(0, 1), block(1, 1)];
            for (index, one) in blocks.iter().enumerate() {
                all += one.0.len();
                for other in &blocks[index + 1..] {
                    over_edges += assert_fit((&one.0, one.1), (&other.0, other.1), 512.0);
                }
            }
        }
        assert!(over_edges > 25 && all > 300, "{over_edges} of {all}");
    }

    #[test]
    fn a_name_over_the_edge_does_not_depend_on_places_its_neighbour_cannot_know() {
        let mut stayed = 0;
        for length in 1..=12 {
            // Each place meets the next one to the left, which is more important, up to places far beyond the edge.
            let block = |column: u32| {
                let mut layer = LayerWriter::default();
                for index in 0..length {
                    let x = 4096 - i32::try_from(column).expect("small") * 4096 - index * 600;
                    let rank = Tag::Number(u64::try_from(100 - index).expect("positive"));
                    let tags = [("class", "town".into()), ("name", "Königswinter".into()), ("rank", rank)];
                    if x >= -4096 {
                        layer.add(Kind::Point, &tags, &[&[[x, 2048]]]);
                    }
                }
                let x = 3000 + column;
                (names(&layer.finish("place"), 14, 2 * x, 0, Language::German), [f64::from(x) * 512.0, 0.0])
            };
            let (one, other) = (block(0), block(1));
            stayed += assert_fit((&one.0, one.1), (&other.0, other.1), 512.0);
        }
        // With one place and with three.
        assert_eq!(stayed, 2);
    }

    #[test]
    fn names_that_stay_do_not_meet() {
        let labels = names(LAKES[0][1], 8, 134, 88, Language::German);

        assert!(labels.len() > 20);
        for (index, one) in labels.iter().enumerate() {
            assert!(labels[index + 1..].iter().all(|other| !one.meets(other)), "{}", one.order.text);
        }
    }

    /// A street along the whole tile, a river as long and a place in the middle of the tile.
    fn town() -> Vec<u8> {
        let mut streets = LayerWriter::default();
        let street = [("class", "primary".into()), ("name", "Hauptstraße".into())];
        streets.add(Kind::Line, &street, &[&[[-64, 1000], [4160, 1000]]]);
        let mut rivers = LayerWriter::default();
        rivers.add(Kind::Line, &[("class", "river".into()), ("name", "Rhein".into())], &[&[[3000, 4160], [3000, -64]]]);
        let mut places = LayerWriter::default();
        let place = [("class", "town".into()), ("name", "Stein".into()), ("rank", 9.into())];
        places.add(Kind::Point, &place, &[&[[2048, 2048]]]);
        [streets.finish("transportation_name"), rivers.finish("waterway"), places.finish("place")].concat()
    }

    #[test]
    fn blocks_of_the_same_vector_tile_show_the_same_names_over_their_edges() {
        let bytes = town();
        let mut over_edges = 0;
        for z in 16..=19 {
            let count = 1u32 << (z - 15);
            let origin = [8700 * count, 5900 * count];
            let block = |column: u32, row: u32| {
                let (x, y) = (origin[0] + column, origin[1] + row);
                (names(&bytes, z, 2 * x, 2 * y, Language::German), [x, y].map(|at| f64::from(at) * 512.0))
            };
            for row in 0..count {
                for column in 0..count {
                    let one = block(column, row);
                    for (right, down) in [(1, 0), (0, 1)] {
                        if column + right < count && row + down < count {
                            let other = block(column + right, row + down);
                            over_edges += assert_fit((&one.0, one.1), (&other.0, other.1), 512.0);
                        }
                    }
                }
            }
        }
        assert!(over_edges > 0);
    }

    #[test]
    fn streets_and_rivers_stay_within_their_vector_tile_and_repeat_only_far_apart() {
        let labels = names(&town(), 15, 2 * 8700, 2 * 5900, Language::German);
        let texts = texts(&labels);

        assert!(texts.contains(&"Hauptstraße") && texts.contains(&"Rhein") && texts.contains(&"Stein"), "{texts:?}");
        let tile = [8700.0 * 512.0, 5900.0 * 512.0];
        for label in labels {
            assert!(
                (0..2).all(|axis| label.bounds.min[axis] >= tile[axis] && label.bounds.max[axis] <= tile[axis] + 512.0)
            );
        }
    }

    #[test]
    fn a_name_is_in_the_language_of_the_map_or_else_in_latin_letters_or_else_as_it_is() {
        let shown = |tags: &[(&str, &str)], language| {
            let mut layer = LayerWriter::default();
            let tags: Vec<(&str, Tag)> =
                [("class", "city")].iter().chain(tags).map(|&(key, value)| (key, value.into())).collect();
            layer.add(Kind::Point, &tags, &[&[[2048, 2048]]]);
            let labels = names(&layer.finish("place"), 12, 0, 0, language);
            texts(&labels).first().map(ToString::to_string)
        };
        let florence = [("name", "Firenze"), ("name:de", "Florenz"), ("name:en", "Florence"), ("name:latin", "x")];
        let sofia = [("name", "София"), ("name:latin", "Sofia"), ("name:de", " ")];

        assert_eq!(shown(&florence, Language::German).as_deref(), Some("Florenz"));
        assert_eq!(shown(&florence, Language::English).as_deref(), Some("Florence"));
        assert_eq!(shown(&sofia, Language::German).as_deref(), Some("Sofia"));
        assert_eq!(shown(&[("name", "София")], Language::German).as_deref(), Some("София"));
        for nothing in ["", "東京", &"x".repeat(101), &"M".repeat(60)] {
            assert_eq!(shown(&[("name", nothing)], Language::German), None, "{nothing}");
        }
    }

    #[test]
    fn of_two_places_that_meet_the_more_important_one_keeps_its_name() {
        let mut layer = LayerWriter::default();
        for (class, name, rank, x) in
            [("village", "Dorf", 1, 2000), ("city", "Stadt", 9, 2040), ("city", "Metropole", 2, 2080)]
        {
            let tags = [("class", class.into()), ("name", name.into()), ("rank", Tag::Number(rank))];
            layer.add(Kind::Point, &tags, &[&[[x, 2048]]]);
        }

        assert_eq!(texts(&names(&layer.finish("place"), 12, 0, 0, Language::German)), ["Metropole"]);
    }

    #[test]
    fn a_place_at_the_edge_of_the_world_shows_on_both_ends() {
        let mut layer = LayerWriter::default();
        let tags = [("class", "country".into()), ("name", "Neuseeland".into()), ("rank", 1.into())];
        layer.add(Kind::Point, &tags, &[&[[4090, 2048]]]);
        let bytes = layer.finish("place");

        // The second zoom level shows the world once, from one vector tile.
        assert_eq!(names(&bytes, 1, 0, 0, Language::German).len(), 2);
    }

    #[test]
    fn small_waters_reach_over_the_edge_and_long_ones_do_not() {
        let labels = |line: &[[i32; 2]]| {
            let mut layer = LayerWriter::default();
            layer.add(Kind::Line, &[("class", "lake".into()), ("name", "Bodensee".into())], &[line]);
            names(&layer.finish("water_name"), 9, 2 * 132, 2 * 88, Language::German)
        };
        let edge = 133.0 * 512.0;

        let small = labels(&[[3600, 2000], [4600, 2100]]);
        assert!(small.iter().any(|label| label.bounds.min[0] < edge && label.bounds.max[0] > edge));
        let cut = labels(&[[3600, 2000], [8192, 2100]]);
        assert!(cut.iter().all(|label| label.bounds.max[0] <= edge));
    }

    #[test]
    fn a_line_with_a_sharp_corner_bears_no_name_there() {
        let mut layer = LayerWriter::default();
        let zigzag: Vec<[i32; 2]> = (0..40).map(|step| [1000 + (step % 2) * 90, 1000 + step * 12]).collect();
        layer.add(
            Kind::Line,
            &[("class", "river".into()), ("name", "Mäander".into())],
            &[&zigzag, &[[7, 7]], &[[9, 9]; 9]],
        );

        let labels = names(&layer.finish("waterway"), 12, 0, 0, Language::German);

        for label in labels {
            let turns: Vec<f64> = label.letters.iter().map(|letter| letter.turn[1].atan2(letter.turn[0])).collect();
            assert!(turns.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.36), "{turns:?}");
        }
    }
}
