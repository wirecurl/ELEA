//! Writes vector tiles for tests.

use crate::mvt::Kind;

/// The tiles of zoom level 7 around the Lake of Constance with their places and lakes, as in `NOTICE`.
pub const LAKES: [[&[u8]; 2]; 2] = [
    [include_bytes!("../tests/tiles/7-66-44.mvt"), include_bytes!("../tests/tiles/7-67-44.mvt")],
    [include_bytes!("../tests/tiles/7-66-45.mvt"), include_bytes!("../tests/tiles/7-67-45.mvt")],
];
/// The first of them.
pub const LAKES_AT: [u32; 2] = [66, 44];

/// Numbers that look random and are the same in every run.
#[derive(Debug)]
pub struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, end: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        u32::try_from((self.0 >> 33) % u64::from(end)).expect("below a u32")
    }
}

pub fn number(value: u64) -> Vec<u8> {
    let mut rest = value;
    let mut bytes = Vec::new();
    while rest >= 0x80 {
        bytes.push(u8::try_from(rest & 0x7f).expect("seven bits") | 0x80);
        rest >>= 7;
    }
    bytes.push(u8::try_from(rest).expect("seven bits"));
    bytes
}

pub fn number_field(field: u64, value: u64) -> Vec<u8> {
    [number(field << 3), number(value)].concat()
}

pub fn bytes_field(field: u64, bytes: &[u8]) -> Vec<u8> {
    [number(field << 3 | 2), number(u64::try_from(bytes.len()).expect("a length")), bytes.to_vec()].concat()
}

fn step(from: i32, to: i32) -> Vec<u8> {
    let step = to - from;
    number(u64::from(((step << 1) ^ (step >> 31)).cast_unsigned()))
}

#[derive(Debug, Clone)]
pub enum Tag {
    Text(String),
    Number(u64),
}

impl From<&str> for Tag {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<u64> for Tag {
    fn from(number: u64) -> Self {
        Self::Number(number)
    }
}

/// A layer that is 4096 units long.
#[derive(Debug, Default)]
pub struct LayerWriter {
    entries: Vec<u8>,
    features: Vec<u8>,
    count: u64,
}

impl LayerWriter {
    pub fn add(&mut self, kind: Kind, tags: &[(&str, Tag)], parts: &[&[[i32; 2]]]) -> &mut Self {
        let mut indices = Vec::new();
        for (key, value) in tags {
            self.entries.extend(bytes_field(3, key.as_bytes()));
            let value = match value {
                Tag::Text(text) => bytes_field(1, text.as_bytes()),
                Tag::Number(value) => number_field(5, *value),
            };
            self.entries.extend(bytes_field(4, &value));
            indices.extend([number(self.count), number(self.count)].concat());
            self.count += 1;
        }
        let mut geometry = Vec::new();
        let mut at = [0; 2];
        for part in parts {
            for (index, &to) in part.iter().enumerate() {
                match index {
                    0 => geometry.extend(number(1 | 1 << 3)),
                    1 => geometry.extend(number(2 | u64::try_from(part.len() - 1).expect("a length") << 3)),
                    _ => {}
                }
                geometry.extend([step(at[0], to[0]), step(at[1], to[1])].concat());
                at = to;
            }
            if kind == Kind::Polygon {
                geometry.extend(number(7 | 1 << 3));
            }
        }
        let kind = match kind {
            Kind::Unknown => 0,
            Kind::Point => 1,
            Kind::Line => 2,
            Kind::Polygon => 3,
        };
        let feature = [bytes_field(2, &indices), number_field(3, kind), bytes_field(4, &geometry)].concat();
        self.features.extend(bytes_field(2, &feature));
        self
    }

    pub fn finish(&self, name: &str) -> Vec<u8> {
        let layer = [
            bytes_field(1, name.as_bytes()),
            self.features.clone(),
            self.entries.clone(),
            number_field(5, 4096),
            number_field(15, 2),
        ];
        bytes_field(3, &layer.concat())
    }
}
