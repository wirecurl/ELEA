//! Draws shapes and names of a vector tile into a picture.

use std::collections::BTreeMap;

use tiny_skia::{ColorU8 as Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Transform};

use crate::mvt::Shape;
use crate::names::Label;
use crate::style::Palette;
use crate::text::Fonts;
use crate::view::View;

/// How far beyond the picture lines still show in it, in pixels of the map: half the widest road.
const MARGIN: f32 = 32.0;
/// The width of the light around letters.
const HALO: f32 = 1.4;

#[derive(Debug)]
pub struct Canvas {
    view: View,
    pixmap: Pixmap,
}

/// What is filled or stroked at once, so that shapes that touch leave no seam.
#[derive(Debug)]
pub struct Outline {
    view: View,
    shown: Rect,
    path: PathBuilder,
}

impl Canvas {
    pub fn new(view: View, land: Color) -> Self {
        let side = view.pixels();
        // Fails only for a picture without pixels or with more than fit the memory.
        let mut pixmap = Pixmap::new(side, side).unwrap_or_else(|| panic!("no picture is {side} pixels long"));
        pixmap.fill(tiny_skia::Color::from_rgba8(land.red(), land.green(), land.blue(), land.alpha()));
        Self { view, pixmap }
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn path(&self) -> Outline {
        let margin = MARGIN * self.view.density();
        let side = crate::to_f32(f64::from(self.pixmap.width()));
        // Smaller than nothing it cannot be.
        let shown = Rect::from_ltrb(-margin, -margin, side + margin, side + margin)
            .unwrap_or_else(|| panic!("a picture has a size"));
        Outline { view: self.view, shown, path: PathBuilder::new() }
    }

    pub fn fill(&mut self, outline: &Outline, color: Color) {
        if let Some(path) = outline.path.clone().finish() {
            self.pixmap.fill_path(&path, &ink(color), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Fills everything that is farther south than this share of the height of the world.
    pub fn fill_south(&mut self, share: f64, color: Color) {
        let side = crate::to_f32(f64::from(self.pixmap.width()));
        let [_, top] = self.view.place([0.0, share * self.view.world()]);
        if let Some(rect) = Rect::from_ltrb(0.0, top.max(0.0), side, side) {
            self.pixmap.fill_rect(rect, &ink(color), Transform::identity(), None);
        }
    }

    /// Draws lines `width` pixels of the map wide.
    pub fn stroke(&mut self, outline: &Outline, color: Color, width: f32) {
        self.stroke_with(outline, color, width, LineCap::Round);
    }

    /// The same with lines that end where they end.
    pub fn stroke_flat(&mut self, outline: &Outline, color: Color, width: f32) {
        self.stroke_with(outline, color, width, LineCap::Butt);
    }

    fn stroke_with(&mut self, outline: &Outline, color: Color, width: f32, line_cap: LineCap) {
        let width = width * self.view.density();
        let stroke = tiny_skia::Stroke { width, line_cap, line_join: LineJoin::Round, ..Default::default() };
        if let Some(path) = outline.path.clone().finish() {
            self.pixmap.stroke_path(&path, &ink(color), &stroke, Transform::identity(), None);
        }
    }

    pub fn write(&mut self, label: &Label, fonts: &Fonts, palette: &Palette) {
        let density = self.view.density();
        let mut path = PathBuilder::new();
        for letter in &label.letters {
            fonts.outline(&letter.glyph, label.setting, letter.place(&self.view), &mut path);
        }
        if let Some((at, radius)) = label.dot {
            let [x, y] = self.view.place(at);
            path.push_circle(x, y, crate::to_f32(radius) * density);
        }
        let Some(path) = path.finish() else { return };
        let halo = tiny_skia::Stroke { width: 2.0 * HALO * density, line_join: LineJoin::Round, ..Default::default() };
        self.pixmap.stroke_path(&path, &ink(palette.halo), &halo, Transform::identity(), None);
        self.pixmap.fill_path(&path, &ink(palette.ink(label.ink)), FillRule::Winding, Transform::identity(), None);
    }

    #[cfg(test)]
    pub fn colors(&self) -> Vec<[u8; 3]> {
        self.pixmap.pixels().iter().map(|pixel| [pixel.red(), pixel.green(), pixel.blue()]).collect()
    }

    /// The tile in this column and row as a PNG without transparency, of a picture that is `count` tiles long.
    pub fn png(&self, column: u32, row: u32, count: u32) -> Vec<u8> {
        let side = self.pixmap.width() / count;
        let at = |tile: u32| usize::try_from(tile * side).unwrap_or(usize::MAX);
        let pixels: Vec<_> = self
            .pixmap
            .pixels()
            .chunks_exact(at(count))
            .skip(at(row))
            .take(at(1))
            .flat_map(|line| &line[at(column)..at(column + 1)])
            .map(|pixel| [pixel.red(), pixel.green(), pixel.blue()])
            .collect();
        // Writing to memory does not fail.
        encode(side, &pixels).unwrap_or_else(|error| panic!("cannot encode a picture: {error}"))
    }
}

impl Outline {
    fn place(&self, extent: u32, point: [i32; 2]) -> [f32; 2] {
        self.view.place(self.view.in_world(extent, point))
    }

    /// Adds the rings of areas, but for those that lie elsewhere.
    pub fn add_areas(&mut self, extent: u32, shape: &Shape) {
        for ring in shape.parts() {
            let points = ring.iter().map(|&point| self.place(extent, point));
            let Some(bounds) = bounds(points.clone()) else { continue };
            if ring.len() < 3 || !meet(&self.shown, bounds) {
                continue;
            }
            let points: Vec<_> = points.collect();
            let mut points = points.into_iter();
            if let Some([x, y]) = points.next() {
                self.path.move_to(x, y);
            }
            for [x, y] in points {
                self.path.line_to(x, y);
            }
            self.path.close();
        }
    }

    /// Adds lines, but for their pieces that lie elsewhere.
    pub fn add_lines(&mut self, extent: u32, shape: &Shape) {
        for line in shape.parts() {
            let mut last = None;
            let mut is_drawing = false;
            for &point in line {
                let to = self.place(extent, point);
                if let Some(from) = last.replace(to) {
                    let shows = bounds([from, to].into_iter()).is_some_and(|bounds| meet(&self.shown, bounds));
                    if shows && !is_drawing {
                        self.path.move_to(from[0], from[1]);
                    }
                    if shows {
                        self.path.line_to(to[0], to[1]);
                    }
                    is_drawing = shows;
                }
            }
        }
    }
}

fn bounds(points: impl Iterator<Item = [f32; 2]>) -> Option<[f32; 4]> {
    points.fold(None, |bounds, [x, y]| {
        let [left, top, right, bottom] = bounds.unwrap_or([x, y, x, y]);
        Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
    })
}

fn meet(shown: &Rect, [left, top, right, bottom]: [f32; 4]) -> bool {
    left <= shown.right() && right >= shown.left() && top <= shown.bottom() && bottom >= shown.top()
}

fn ink(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.red(), color.green(), color.blue(), color.alpha());
    paint
}

/// Writes a PNG with a palette, a third of the size and time of one without.
fn encode(side: u32, pixels: &[[u8; 3]]) -> Result<Vec<u8>, png::EncodingError> {
    let (palette, indices) = reduce(pixels);
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, side, side);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(palette.into_flattened());
    encoder.set_compression(png::Compression::Balanced);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&indices)?;
    writer.finish()?;
    Ok(bytes)
}

/// At most 256 colours for the picture and which of them each pixel has. Only the soft edges of shapes have more, a few
/// hundred that are nearly alike: of those the most frequent stands for its neighbours, so areas keep their colour.
fn reduce(pixels: &[[u8; 3]]) -> (Vec<[u8; 3]>, Vec<u8>) {
    let runs: Vec<_> = pixels.chunk_by(|one, next| one == next).map(|run| (run[0], run.len())).collect();
    let mut sorted = runs.clone();
    sorted.sort_unstable();
    let counts: Vec<_> = sorted
        .chunk_by(|one, next| one.0 == next.0)
        .map(|same| (same[0].0, same.iter().map(|(_, len)| len).sum::<usize>()))
        .collect();
    let near = |color: [u8; 3], shift: u32| color.map(|part| part >> shift);
    let mut shift = 0;
    let palette = loop {
        let mut best: BTreeMap<[u8; 3], (usize, [u8; 3])> = BTreeMap::new();
        for &(color, count) in &counts {
            let entry = best.entry(near(color, shift)).or_default();
            *entry = (*entry).max((count, color));
        }
        if best.len() <= 256 {
            break best;
        }
        shift += 1;
    };
    let places: BTreeMap<[u8; 3], u8> = palette.keys().copied().zip(0..=u8::MAX).collect();
    let indices: Vec<u8> = counts.iter().map(|&(color, _)| places[&near(color, shift)]).collect();
    let mut reduced = Vec::with_capacity(pixels.len());
    for (color, len) in runs {
        let index = indices[counts.partition_point(|(other, _)| *other < color)];
        reduced.extend(std::iter::repeat_n(index, len));
    }
    (palette.into_values().map(|(_, color)| color).collect(), reduced)
}

#[cfg(test)]
mod tests {
    use super::{encode, reduce};

    fn decode(bytes: &[u8]) -> Vec<[u8; 3]> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info().expect("a PNG");
        let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
        reader.next_frame(&mut pixels).expect("a frame");
        pixels.as_chunks().0.to_vec()
    }

    #[test]
    fn a_picture_with_few_colours_keeps_them_all() {
        let pixels: Vec<[u8; 3]> = (0..=255).map(|at| [at, 255 - at, at / 2]).collect();

        assert_eq!(decode(&encode(16, &pixels).expect("encoded")), pixels);
        assert_eq!(decode(&encode(16, &[[7; 3]; 256]).expect("encoded")), [[7; 3]; 256]);
    }

    #[test]
    fn of_too_many_colours_the_frequent_ones_stay_and_the_others_change_little() {
        let mut pixels = vec![[0xc3, 0xcb, 0xcf]; 5000];
        pixels.extend(
            (0..16u8).flat_map(|r| (0..16u8).flat_map(move |g| (0..4u8).map(move |b| [r * 3, g * 3, 200 + b]))),
        );

        let (palette, indices) = reduce(&pixels);

        assert!(palette.len() <= 256);
        for (pixel, index) in pixels.iter().zip(indices) {
            let shown = palette[usize::from(index)];
            assert!(pixel.iter().zip(shown).all(|(one, other)| one.abs_diff(other) < 8), "{pixel:?} {shown:?}");
        }
        assert!(palette.contains(&[0xc3, 0xcb, 0xcf]));
    }
}
