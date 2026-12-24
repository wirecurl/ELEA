//! Draws the map of Elea as pictures from vector tiles in the schema of `OpenMapTiles`: quiet, nearly without colour, so
//! that the photos on it stand out, in a light and a dark look.
//!
//! A picture shows a [`Block`] of the map. Blocks are drawn apart, each from the one vector tile it lies in, and fit
//! together at their edges, names included.

mod draw;
mod mvt;
mod names;
mod paint;
mod style;
mod text;
mod view;

pub use mvt::BadTile;
use mvt::{Shape, VectorTile};
use paint::Canvas;
pub use style::Look;
use text::Fonts;
use view::View;

/// The highest zoom level of the pictures' tiles. The vector tiles end at [`MOST_DETAIL`], from which the rest is drawn.
pub const MAX_ZOOM: u8 = 19;
/// The highest zoom level of the vector tiles.
pub const MOST_DETAIL: u8 = 14;
/// Counts up with every change of what the map looks like, so that pictures of before are known as such.
pub const EDITION: u32 = 1;

const LAYERS: [&str; 11] = [
    "aeroway",
    "boundary",
    "building",
    "landcover",
    "landuse",
    "place",
    "transportation",
    "transportation_name",
    "water",
    "water_name",
    "waterway",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    German,
    English,
}

/// A tile of the Web Mercator grid: at zoom level `z` there are 2^z by 2^z of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tile {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl Tile {
    /// The tile, when it exists at that zoom level.
    #[must_use]
    pub fn new(z: u8, x: u32, y: u32) -> Option<Self> {
        let size = 1u32 << z.min(MAX_ZOOM);
        (z <= MAX_ZOOM && x < size && y < size).then_some(Self { z, x, y })
    }
}

/// What is drawn at once: two by two tiles of 256 pixels, which are one tile of 512 of the zoom level before, or the
/// single tile of the first level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Block {
    /// The first of its tiles.
    first: Tile,
}

impl Block {
    /// The block that holds a tile.
    #[must_use]
    pub fn of(tile: Tile) -> Self {
        Self { first: Tile { x: tile.x & !1, y: tile.y & !1, ..tile } }
    }

    /// The vector tile from which the block is drawn.
    #[must_use]
    pub fn vector_tile(self) -> Tile {
        let Tile { z, x, y } = self.whole();
        let over = z.saturating_sub(MOST_DETAIL);
        Tile { z: z - over, x: x >> over, y: y >> over }
    }

    /// The block as one tile.
    fn whole(self) -> Tile {
        let Tile { z, x, y } = self.first;
        Tile { z: z.saturating_sub(1), x: x / 2, y: y / 2 }
    }

    /// How many tiles it is long.
    fn tiles(self) -> u32 {
        if self.first.z == 0 { 1 } else { 2 }
    }
}

/// How a block is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Style {
    pub look: Look,
    pub language: Language,
    /// Two pixels in each direction for one, for dense screens.
    pub is_double: bool,
}

/// Draws blocks. It holds the typeface and is made once.
#[derive(Debug)]
pub struct Artist {
    fonts: Fonts,
}

impl Artist {
    #[must_use]
    #[expect(clippy::new_without_default, reason = "reading the typeface is not a default")]
    pub fn new() -> Self {
        Self { fonts: Fonts::new() }
    }

    /// Draws the tiles of `block` as PNGs from the bytes of its vector tile, unpacked. It takes a processor some
    /// hundredths of a second.
    pub fn draw(&self, block: Block, style: Style, bytes: &[u8]) -> Result<Vec<(Tile, Vec<u8>)>, BadTile> {
        let canvas = self.paint(block, style, bytes)?;
        let Tile { z, x, y } = block.first;
        let places = (0..block.tiles()).flat_map(|row| (0..block.tiles()).map(move |column| (column, row)));
        Ok(places
            .map(|(column, row)| (Tile { z, x: x + column, y: y + row }, canvas.png(column, row, block.tiles())))
            .collect())
    }

    fn paint(&self, block: Block, style: Style, bytes: &[u8]) -> Result<Canvas, BadTile> {
        let tile = VectorTile::read(bytes, &LAYERS)?;
        let view = View::new(block, if style.is_double { 2.0 } else { 1.0 });
        let palette = style.look.palette();
        let mut shape = Shape::default();
        let mut canvas = Canvas::new(view, palette.land);
        draw::ground(&mut canvas, &tile, palette, &mut shape)?;
        draw::ways(&mut canvas, &tile, palette, &mut shape)?;
        draw::borders(&mut canvas, &tile, palette, &mut shape)?;
        // The first level is half as large as names need.
        if block.first.z > 0 {
            for label in names::choose(&tile, &view, style.language, &self.fonts, &mut shape)? {
                canvas.write(&label, &self.fonts, palette);
            }
        }
        Ok(canvas)
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a pixel of a picture, for which half the digits are plenty")]
fn to_f32(value: f64) -> f32 {
    value as f32
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "what does not fit is limited")]
fn to_u16(value: f64) -> u16 {
    value as u16
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "what does not fit is limited")]
fn to_u8(value: f32) -> u8 {
    value.round() as u8
}

#[cfg(test)]
mod testing;

#[cfg(test)]
mod tests {
    use super::{Artist, Block, Language, Look, MAX_ZOOM, Style, Tile};
    use crate::mvt::Kind;
    use crate::paint::Canvas;
    use crate::testing::{Dice, LAKES, LayerWriter, Tag};

    const STYLE: Style = Style { look: Look::Light, language: Language::German, is_double: false };

    fn tile(z: u8, x: u32, y: u32) -> Tile {
        Tile::new(z, x, y).expect("a tile")
    }

    /// The colours of a rectangle of the picture.
    fn cut(canvas: &Canvas, [left, top]: [usize; 2], [width, height]: [usize; 2]) -> Vec<[u8; 3]> {
        canvas
            .colors()
            .as_chunks::<512>()
            .0
            .iter()
            .skip(top)
            .take(height)
            .flat_map(|line| line[left..left + width].to_vec())
            .collect()
    }

    /// Rounding may change a soft edge by a step.
    fn assert_alike(one: &[[u8; 3]], other: &[[u8; 3]]) {
        assert_eq!(one.len(), other.len());
        for (one, other) in one.iter().zip(other) {
            assert!(one.iter().zip(other).all(|(one, other)| one.abs_diff(*other) <= 1), "{one:?} {other:?}");
        }
    }

    #[test]
    fn a_tile_lies_within_the_grid_of_its_zoom_level() {
        assert!(Tile::new(0, 0, 0).is_some());
        assert!(Tile::new(19, 524_287, 524_287).is_some());
        assert!(Tile::new(0, 1, 0).is_none());
        assert!(Tile::new(3, 0, 8).is_none());
        assert!(Tile::new(20, 0, 0).is_none());
        assert!(Tile::new(u8::MAX, 0, 0).is_none());
    }

    #[test]
    fn a_block_is_drawn_from_the_vector_tile_it_lies_in() {
        let vector_tile = |z, x, y| Block::of(tile(z, x, y)).vector_tile();

        assert_eq!(vector_tile(0, 0, 0), tile(0, 0, 0));
        assert_eq!(vector_tile(1, 1, 1), tile(0, 0, 0));
        assert_eq!(vector_tile(8, 133, 88), tile(7, 66, 44));
        assert_eq!(vector_tile(15, 17_409, 11_943), tile(14, 8704, 5971));
        assert_eq!(vector_tile(19, 524_287, 0), tile(14, 16_383, 0));
        assert_eq!(Block::of(tile(8, 133, 88)), Block::of(tile(8, 132, 89)));
        assert_ne!(Block::of(tile(8, 133, 88)), Block::of(tile(8, 134, 88)));
    }

    #[test]
    fn draws_every_tile_of_a_block_in_both_sizes() {
        let artist = Artist::new();
        let size = |png: &[u8]| {
            let reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().expect("a PNG");
            (reader.info().width, reader.info().height)
        };
        for (is_double, side) in [(false, 256), (true, 512)] {
            let style = Style { is_double, ..STYLE };

            let world = artist.draw(Block::of(tile(0, 0, 0)), style, &[]).expect("drawn");
            let block = artist.draw(Block::of(tile(MAX_ZOOM, 5, 6)), style, &[]).expect("drawn");

            assert_eq!(
                world.iter().map(|(tile, png)| (*tile, size(png))).collect::<Vec<_>>(),
                [(tile(0, 0, 0), (side, side))]
            );
            assert_eq!(
                block.iter().map(|(tile, _)| *tile).collect::<Vec<_>>(),
                [tile(MAX_ZOOM, 4, 6), tile(MAX_ZOOM, 5, 6), tile(MAX_ZOOM, 4, 7), tile(MAX_ZOOM, 5, 7)]
            );
            assert!(block.iter().all(|(_, png)| size(png) == (side, side)));
        }
    }

    #[test]
    fn what_lies_over_the_edge_of_a_block_goes_on_in_the_next() {
        let artist = Artist::new();
        // The same lake, road and town at the edge between two tiles and in the middle of one.
        let paint = |x: u32, at: i32| {
            let mut water = LayerWriter::default();
            let ring = [[at - 300, 1000], [at + 250, 1100], [at + 100, 1500]];
            water.add(Kind::Polygon, &[("class", "lake".into())], &[&ring]);
            let mut roads = LayerWriter::default();
            roads.add(
                Kind::Line,
                &[("class", "motorway".into())],
                &[&[[at - 600, 2500], [at, 2300], [at + 600, 2600]]],
            );
            let mut places = LayerWriter::default();
            let town = [("class", "town".into()), ("name", "Überlingen".into()), ("rank", Tag::Number(8))];
            places.add(Kind::Point, &town, &[&[[at, 1500]]]);
            let bytes = [water.finish("water"), roads.finish("transportation"), places.finish("place")].concat();
            artist.paint(Block::of(tile(9, 2 * x, 176)), STYLE, &bytes).expect("drawn")
        };
        let (left, right, whole) = (paint(131, 4096), paint(132, 0), paint(132, 2048));

        let size = [70, 512];
        assert_alike(&cut(&left, [442, 0], size), &cut(&whole, [186, 0], size));
        assert_alike(&cut(&right, [0, 0], size), &cut(&whole, [256, 0], size));
        assert!(cut(&whole, [0, 0], size) != cut(&whole, [256, 0], size), "something is drawn");
    }

    #[test]
    fn the_far_south_is_ice_also_where_the_tiles_have_the_sea_below_it() {
        let artist = Artist::new();
        let all = [[0, 0], [4096, 0], [4096, 4096], [0, 4096]];
        let mut water = LayerWriter::default();
        water.add(Kind::Polygon, &[("class", "ocean".into())], &[&all]);
        let sea = water.finish("water");
        let mut land = LayerWriter::default();
        let shelf = [("class", "ice".into()), ("subclass", "ice_shelf".into())];
        land.add(Kind::Polygon, &shelf, &[&[[0, 0], [2048, 0], [2048, 4096], [0, 4096]]]);
        let with_shelf = [land.finish("landcover"), sea.clone()].concat();
        let colors = |tile: Tile, bytes: &[u8]| {
            let picture = artist.paint(Block::of(tile), STYLE, bytes).expect("drawn").colors();
            let side = picture.len().isqrt();
            [(1, 1), (side - 2, 1), (1, side - 2)].map(|(x, y)| picture[y * side + x])
        };
        let [ice, water] = [STYLE.look.palette().ice, STYLE.look.palette().water]
            .map(|color| [color.red(), color.green(), color.blue()]);

        assert_eq!(colors(tile(0, 0, 0), &sea), [water, water, ice]);
        assert_eq!(colors(tile(4, 0, 8), &sea), [water; 3], "the equator");
        assert_eq!(colors(tile(4, 0, 15), &sea), [ice; 3], "beyond it");
        assert_eq!(colors(tile(4, 0, 11), &with_shelf), [ice, water, ice]);
    }

    #[test]
    fn looks_and_languages_differ() {
        let artist = Artist::new();
        let draw = |style| artist.draw(Block::of(tile(8, 134, 90)), style, LAKES[1][1]).expect("drawn");

        let light = draw(STYLE);

        assert!(light == draw(STYLE), "the same again");
        assert_ne!(light, draw(Style { look: Look::Dark, ..STYLE }));
        assert_ne!(light, draw(Style { language: Language::English, ..STYLE }));
    }

    #[test]
    fn a_broken_tile_is_refused_or_drawn_but_never_fatal() {
        let artist = Artist::new();
        let block = Block::of(tile(8, 132, 88));
        let whole = LAKES[0][0];
        let mut dice = Dice(1);
        let mut refused = 0;
        for _ in 0..150 {
            let mut bytes = whole.to_vec();
            for _ in 0..=dice.below(4) {
                let at = usize::try_from(dice.below(u32::try_from(bytes.len()).expect("small"))).expect("small");
                bytes[at] = u8::try_from(dice.below(256)).expect("a byte");
            }
            if dice.below(3) == 0 {
                bytes.truncate(usize::try_from(dice.below(u32::try_from(whole.len()).expect("small"))).expect("small"));
            }
            refused += u32::from(artist.draw(block, STYLE, &bytes).is_err());
        }
        assert!(refused > 0);
    }
}
