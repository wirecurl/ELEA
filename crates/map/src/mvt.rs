//! Reads Mapbox Vector Tiles, version 2 of the specification.
//!
//! The tiles come from a stranger, so everything that could grow beyond what a tile of the world needs has a limit, and
//! nothing is copied that is not drawn: a decoder generated from the schema would build a struct for each of up to
//! millions of features first.

use thiserror::Error;

/// Far above the densest tiles of the world, which have some ten thousand features and a few hundred thousand points.
const MOST_LAYERS: usize = 64;
const MOST_ENTRIES: usize = 500_000;
const MOST_POINTS: usize = 2_000_000;
/// How far beyond the tile a point may lie, in tiles: the world's tiles reach one to each side.
const MOST_OVERHANG: i32 = 4;
const MOST_EXTENT: u32 = 1 << 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BadTile {
    #[error("the vector tile is malformed")]
    Malformed,
    #[error("the vector tile holds more than a tile of a map does")]
    TooLarge,
}

/// The fields of a protobuf message.
#[derive(Debug, Clone, Copy)]
struct Reader<'a>(&'a [u8]);

#[derive(Debug, Clone, Copy)]
enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    /// A fixed-width number, of which the map uses none.
    Fixed,
}

impl<'a> Reader<'a> {
    fn varint(&mut self) -> Result<u64, BadTile> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = self.0.split_first().ok_or(BadTile::Malformed)?;
            self.0 = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(value);
            }
        }
        Err(BadTile::Malformed)
    }

    fn number(&mut self) -> Result<u32, BadTile> {
        u32::try_from(self.varint()?).map_err(|_| BadTile::Malformed)
    }

    fn bytes(&mut self, len: u64) -> Result<&'a [u8], BadTile> {
        let len = usize::try_from(len).map_err(|_| BadTile::Malformed)?;
        let (bytes, rest) = self.0.split_at_checked(len).ok_or(BadTile::Malformed)?;
        self.0 = rest;
        Ok(bytes)
    }

    fn field(&mut self) -> Result<Option<(u64, Field<'a>)>, BadTile> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let key = self.varint()?;
        let field = match key & 7 {
            0 => Field::Number(self.varint()?),
            1 => self.bytes(8).map(|_| Field::Fixed)?,
            2 => {
                let len = self.varint()?;
                Field::Bytes(self.bytes(len)?)
            }
            5 => self.bytes(4).map(|_| Field::Fixed)?,
            _ => return Err(BadTile::Malformed),
        };
        Ok(Some((key >> 3, field)))
    }
}

fn text(bytes: &[u8]) -> Result<&str, BadTile> {
    std::str::from_utf8(bytes).map_err(|_| BadTile::Malformed)
}

/// What a feature says about itself, as far as the map asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value<'a> {
    Text(&'a str),
    Number(i64),
    Other,
}

impl<'a> Value<'a> {
    fn read(bytes: &'a [u8]) -> Result<Self, BadTile> {
        let mut reader = Reader(bytes);
        let mut value = Self::Other;
        while let Some((number, field)) = reader.field()? {
            value = match (number, field) {
                (1, Field::Bytes(bytes)) => Self::Text(text(bytes)?),
                (4 | 5, Field::Number(number)) => Self::Number(number.cast_signed()),
                (6, Field::Number(number)) => Self::Number((number >> 1).cast_signed() ^ -(number & 1).cast_signed()),
                (7, Field::Number(number)) => Self::Number(i64::from(number != 0)),
                _ => value,
            };
        }
        Ok(value)
    }
}

/// The layers of a tile that the map draws.
#[derive(Debug, Default)]
pub struct VectorTile<'a> {
    layers: Vec<Layer<'a>>,
}

#[derive(Debug, Default)]
pub struct Layer<'a> {
    name: &'a str,
    extent: u32,
    keys: Vec<&'a str>,
    values: Vec<Value<'a>>,
    features: Vec<Feature<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Unknown,
    Point,
    Line,
    Polygon,
}

#[derive(Debug, Clone, Copy)]
pub struct Feature<'a> {
    pub kind: Kind,
    tags: &'a [u8],
    geometry: &'a [u8],
}

impl<'a> VectorTile<'a> {
    /// Reads those layers of the tile whose name is `wanted`. No bytes at all are a tile without anything on it.
    pub fn read(bytes: &'a [u8], wanted: &[&str]) -> Result<Self, BadTile> {
        let mut reader = Reader(bytes);
        let mut tile = Self::default();
        let mut entries = 0;
        while let Some((number, field)) = reader.field()? {
            let (3, Field::Bytes(layer)) = (number, field) else { continue };
            if !wanted.contains(&Layer::name_of(layer)?) {
                continue;
            }
            if tile.layers.len() == MOST_LAYERS {
                return Err(BadTile::TooLarge);
            }
            tile.layers.push(Layer::read(layer, &mut entries)?);
        }
        Ok(tile)
    }

    #[must_use]
    pub fn layer(&self, name: &str) -> Option<&Layer<'a>> {
        self.layers.iter().find(|layer| layer.name == name)
    }
}

impl<'a> Layer<'a> {
    fn name_of(bytes: &'a [u8]) -> Result<&'a str, BadTile> {
        let mut reader = Reader(bytes);
        while let Some((number, field)) = reader.field()? {
            if let (1, Field::Bytes(name)) = (number, field) {
                return text(name);
            }
        }
        Err(BadTile::Malformed)
    }

    fn read(bytes: &'a [u8], entries: &mut usize) -> Result<Self, BadTile> {
        let mut reader = Reader(bytes);
        let mut layer = Self { extent: 4096, ..Self::default() };
        while let Some((number, field)) = reader.field()? {
            match (number, field) {
                (1, Field::Bytes(name)) => layer.name = text(name)?,
                (2, Field::Bytes(feature)) => layer.features.push(Feature::read(feature)?),
                (3, Field::Bytes(key)) => layer.keys.push(text(key)?),
                (4, Field::Bytes(value)) => layer.values.push(Value::read(value)?),
                (5, Field::Number(extent)) => {
                    layer.extent = u32::try_from(extent)
                        .ok()
                        .filter(|extent| (1..=MOST_EXTENT).contains(extent))
                        .ok_or(BadTile::Malformed)?;
                }
                _ => continue,
            }
            *entries += 1;
            if *entries > MOST_ENTRIES {
                return Err(BadTile::TooLarge);
            }
        }
        Ok(layer)
    }

    /// How many units of its coordinates the tile is long.
    #[must_use]
    pub fn extent(&self) -> u32 {
        self.extent
    }

    pub fn features(&self) -> impl Iterator<Item = &Feature<'a>> {
        self.features.iter()
    }

    /// What `feature` of this layer says under `key`.
    #[must_use]
    pub fn get(&self, feature: &Feature<'a>, key: &str) -> Option<Value<'a>> {
        let mut tags = Reader(feature.tags);
        while let (Ok(name), Ok(value)) = (tags.number(), tags.number()) {
            if usize::try_from(name).ok().and_then(|name| self.keys.get(name)) == Some(&key) {
                return usize::try_from(value).ok().and_then(|value| self.values.get(value)).copied();
            }
        }
        None
    }

    #[must_use]
    pub fn text(&self, feature: &Feature<'a>, key: &str) -> Option<&'a str> {
        match self.get(feature, key) {
            Some(Value::Text(text)) => Some(text),
            _ => None,
        }
    }

    #[must_use]
    pub fn number(&self, feature: &Feature<'a>, key: &str) -> Option<i64> {
        match self.get(feature, key) {
            Some(Value::Number(number)) => Some(number),
            _ => None,
        }
    }
}

impl<'a> Feature<'a> {
    fn read(bytes: &'a [u8]) -> Result<Self, BadTile> {
        let mut reader = Reader(bytes);
        let mut feature = Self { kind: Kind::Unknown, tags: &[], geometry: &[] };
        while let Some((number, field)) = reader.field()? {
            match (number, field) {
                (2, Field::Bytes(tags)) => feature.tags = tags,
                (3, Field::Number(kind)) => {
                    feature.kind = match kind {
                        1 => Kind::Point,
                        2 => Kind::Line,
                        3 => Kind::Polygon,
                        _ => Kind::Unknown,
                    };
                }
                (4, Field::Bytes(geometry)) => feature.geometry = geometry,
                _ => {}
            }
        }
        Ok(feature)
    }
}

/// The points of features in the units of their layer, in one place for all of them so it is allocated once.
#[derive(Debug, Default)]
pub struct Shape {
    points: Vec<[i32; 2]>,
    /// Where each part of the feature, a line, a ring or some points, ends in `points`.
    ends: Vec<usize>,
    total: usize,
}

impl Shape {
    /// Reads the geometry of `feature`, a feature of `layer`, in place of what was read before.
    pub fn read(&mut self, layer: &Layer<'_>, feature: &Feature<'_>) -> Result<(), BadTile> {
        const MOVE_TO: u32 = 1;
        const LINE_TO: u32 = 2;
        const CLOSE_PATH: u32 = 7;

        self.points.clear();
        self.ends.clear();
        let extent = i32::try_from(layer.extent).map_err(|_| BadTile::Malformed)?;
        let inside = -MOST_OVERHANG * extent..=(MOST_OVERHANG + 1) * extent;
        let mut reader = Reader(feature.geometry);
        let mut at = [0i32; 2];
        while !reader.0.is_empty() {
            let command = reader.number()?;
            let (command, count) = (command & 7, command >> 3);
            match command {
                MOVE_TO => self.end_part(),
                LINE_TO if !self.points.is_empty() => {}
                CLOSE_PATH => continue,
                _ => return Err(BadTile::Malformed),
            }
            for _ in 0..count {
                for axis in &mut at {
                    let step = reader.number()?;
                    let step = (step >> 1).cast_signed() ^ -(step & 1).cast_signed();
                    *axis = axis.checked_add(step).filter(|axis| inside.contains(axis)).ok_or(BadTile::Malformed)?;
                }
                self.points.push(at);
                self.total += 1;
                if self.total > MOST_POINTS {
                    return Err(BadTile::TooLarge);
                }
            }
        }
        self.end_part();
        Ok(())
    }

    fn end_part(&mut self) {
        if self.points.len() > self.ends.last().copied().unwrap_or(0) {
            self.ends.push(self.points.len());
        }
    }

    pub fn parts(&self) -> impl Iterator<Item = &[[i32; 2]]> {
        let mut start = 0;
        self.ends.iter().map(move |&end| {
            let part = &self.points[start..end];
            start = end;
            part
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{BadTile, Kind, MOST_ENTRIES, MOST_POINTS, Shape, Value, VectorTile};
    use crate::testing::{LayerWriter, bytes_field, number, number_field};

    fn layer(fields: &[Vec<u8>]) -> Vec<u8> {
        bytes_field(3, &[bytes_field(1, b"water"), fields.concat()].concat())
    }

    fn geometry(numbers: &[u64]) -> Vec<u8> {
        let geometry: Vec<u8> = numbers.iter().flat_map(|&value| number(value)).collect();
        layer(&[bytes_field(2, &[number_field(3, 2), bytes_field(4, &geometry)].concat())])
    }

    fn shape(bytes: &[u8]) -> Result<Vec<Vec<[i32; 2]>>, BadTile> {
        let tile = VectorTile::read(bytes, &["water"])?;
        let layer = tile.layer("water").expect("the layer");
        let mut shape = Shape::default();
        for feature in layer.features() {
            shape.read(layer, feature)?;
        }
        Ok(shape.parts().map(<[_]>::to_vec).collect())
    }

    #[test]
    fn reads_the_wanted_layers_with_what_their_features_say() {
        let mut water = LayerWriter::default();
        water.add(
            Kind::Polygon,
            &[("class", "lake".into()), ("depth", 254.into())],
            &[&[[0, 0], [10, 0], [10, -5]], &[[2, -1], [3, -1], [3, -2]]],
        );
        let bytes = [water.finish("water"), water.finish("poi")].concat();

        let tile = VectorTile::read(&bytes, &["water"]).expect("a tile");

        assert!(tile.layer("poi").is_none());
        let layer = tile.layer("water").expect("the layer");
        let feature = layer.features().next().expect("a feature");
        assert_eq!((feature.kind, layer.extent()), (Kind::Polygon, 4096));
        assert_eq!(layer.text(feature, "class"), Some("lake"));
        assert_eq!(layer.number(feature, "depth"), Some(254));
        assert_eq!((layer.text(feature, "depth"), layer.get(feature, "name")), (None, None));
        assert_eq!(shape(&bytes), Ok(vec![vec![[0, 0], [10, 0], [10, -5]], vec![[2, -1], [3, -1], [3, -2]]]));
    }

    #[test]
    fn reads_every_kind_of_number() {
        let read = |bytes: Vec<u8>| Value::read(bytes.leak());

        assert_eq!(read(number_field(4, u64::MAX)), Ok(Value::Number(-1)));
        assert_eq!(read(number_field(5, 7)), Ok(Value::Number(7)));
        assert_eq!(read(number_field(6, 3)), Ok(Value::Number(-2)));
        assert_eq!(read(number_field(7, 1)), Ok(Value::Number(1)));
        assert_eq!(read([number(3 << 3 | 1), vec![0; 8]].concat()), Ok(Value::Other));
        assert_eq!(read([number(2 << 3 | 5), vec![0; 4]].concat()), Ok(Value::Other));
        assert_eq!(read(bytes_field(1, &[0xff])), Err(BadTile::Malformed));
    }

    #[test]
    fn nothing_is_a_tile_without_layers() {
        assert!(VectorTile::read(&[], &["water"]).is_ok_and(|tile| tile.layer("water").is_none()));
    }

    #[test]
    fn refuses_what_is_no_tile() {
        for bytes in [
            b"<html>".to_vec(),
            vec![0xff; 12],
            number(3 << 3 | 2),
            [number(3 << 3 | 2), number(u64::MAX)].concat(),
            bytes_field(3, b""),
            layer(&[number_field(5, 0)]),
            layer(&[number_field(5, 1 << 40)]),
            layer(&[bytes_field(3, &[0xff])]),
        ] {
            assert!(VectorTile::read(&bytes, &["water"]).is_err(), "{bytes:?}");
        }
        for geometry in [
            // A line that goes on beyond its data, one that starts nowhere, an unknown command, and places far away.
            geometry(&[1 | 1 << 3, 0, 0, 2 | u64::from(u32::MAX >> 3) << 3, 2, 2]),
            geometry(&[2 | 1 << 3, 2, 2]),
            geometry(&[5 | 1 << 3, 2, 2]),
            geometry(&[1 | 1 << 3, u64::from(u32::MAX), 0]),
            geometry(&[1 | 1 << 3, 2 * 5 * 4096 + 2, 0]),
            geometry(&[1 | 1 << 3, u64::MAX, 0]),
        ] {
            assert_eq!(shape(&geometry), Err(BadTile::Malformed));
        }
    }

    #[test]
    fn a_tag_that_names_nothing_says_nothing() {
        let feature = bytes_field(2, &bytes_field(2, &[0, 9, 9, 0, 0]));
        let bytes = layer(&[feature, bytes_field(3, b"class")]);
        let tile = VectorTile::read(&bytes, &["water"]).expect("a tile");
        let layer = tile.layer("water").expect("the layer");

        assert!(layer.features().all(|feature| layer.get(feature, "class").is_none()));
    }

    #[test]
    fn refuses_more_than_a_map_holds() {
        let features = bytes_field(2, &[]).repeat(MOST_ENTRIES + 1);
        let points = [vec![1 | 1 << 3, 0, 0], number(2 | u64::from(u32::MAX >> 3) << 3), vec![0; 2 * MOST_POINTS]];
        let points = bytes_field(2, &bytes_field(4, &points.concat()));

        assert!(matches!(VectorTile::read(&layer(&[features]), &["water"]), Err(BadTile::TooLarge)));
        assert!(VectorTile::read(&layer(&[]).repeat(65), &["water"]).is_err());
        assert_eq!(shape(&layer(&[points])), Err(BadTile::TooLarge));
    }
}
