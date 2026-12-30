//! A camera file made from scratch, also for the tests of the server.

type Field = (u16, u16, u32, Vec<u8>);

fn number(tag: u16, value: u32) -> Field {
    (tag, 4, 1, value.to_le_bytes().to_vec())
}

fn bytes(tag: u16, kind: u16, bytes: &[u8]) -> Field {
    (tag, kind, u32::try_from(bytes.len()).expect("few"), bytes.to_vec())
}

fn fractions(tag: u16, kind: u16, values: &[u32], of: u32) -> Field {
    let bytes = values.iter().flat_map(|value| [value.to_le_bytes(), of.to_le_bytes()].concat()).collect();
    (tag, kind, u32::try_from(values.len()).expect("few"), bytes)
}

/// A directory that lies `at` this place of the file, with all that belongs to it.
fn directory(at: usize, fields: Vec<Field>) -> Vec<u8> {
    let behind = at + 2 + 12 * fields.len() + 4;
    let mut directory = u16::try_from(fields.len()).expect("few").to_le_bytes().to_vec();
    let mut more = Vec::new();
    for (tag, kind, count, mut value) in fields {
        directory.extend([tag.to_le_bytes(), kind.to_le_bytes()].concat());
        directory.extend(count.to_le_bytes());
        if value.len() > 4 {
            directory.extend(u32::try_from(behind + more.len()).expect("small").to_le_bytes());
            more.extend(value);
        } else {
            value.resize(4, 0);
            directory.extend(value);
        }
    }
    directory.extend([0; 4]);
    [directory, more].concat()
}

/// What a sensor saw.
#[derive(Debug, Clone, Copy)]
pub struct Sensor<'a> {
    /// In 16 bits each.
    pub values: &'a [u8],
    pub channels: u32,
    /// The colours of a square of its mosaic, red, green and blue counted from 0. Without them each pixel has a value for
    /// each channel.
    pub filters: &'a [u8],
    /// What it sees of white, in tenths.
    pub white: [u32; 3],
}

impl<'a> Sensor<'a> {
    pub fn bayer(values: &'a [u8]) -> Self {
        Self { values, channels: 1, filters: &[0, 1, 1, 2], white: [10; 3] }
    }
}

/// A DNG of `width` x `height` pixels with a sensor's 16-bit values behind a colour filter array, a JPEG as its preview,
/// or both.
pub fn dng(width: u16, height: u16, orientation: u32, sensor: Option<&[u8]>, jpeg: Option<&[u8]>) -> Vec<u8> {
    dng_of([width, height], orientation, sensor.map(Sensor::bayer), jpeg)
}

/// The same with other sensors.
pub fn dng_of([width, height]: [u16; 2], orientation: u32, sensor: Option<Sensor<'_>>, jpeg: Option<&[u8]>) -> Vec<u8> {
    const HEAD: usize = 8;
    let Sensor { values, channels, filters, white } = sensor.unwrap_or(Sensor::bayer(&[]));
    let sensor = sensor.map(|_| values);
    let side = u8::try_from(filters.len().isqrt()).expect("small");
    let image = |content: &[u8], place: usize, is_sensor: bool| {
        let mut fields = vec![
            number(254, u32::from(!is_sensor)),
            number(256, width.into()),
            number(257, height.into()),
            number(258, 16),
            number(259, if is_sensor { 1 } else { 7 }),
            number(262, if filters.is_empty() { 34892 } else { 32803 }),
            number(273, u32::try_from(place).expect("small")),
            number(277, channels),
            number(278, height.into()),
            number(279, u32::try_from(content.len()).expect("small")),
            number(50717, 0xffff),
        ];
        if !filters.is_empty() {
            fields.extend([(33421, 3, 2, vec![side, 0, side, 0]), bytes(33422, 1, filters)]);
        }
        fields
    };
    let camera = || {
        [
            bytes(271, 2, b"Elea\0"),
            bytes(272, 2, b"Test\0"),
            number(274, orientation),
            bytes(50706, 1, &[1, 4, 0, 0]),
            bytes(50708, 2, b"Elea Test\0"),
            fractions(50721, 10, &[1, 0, 0, 0, 1, 0, 0, 0, 1], 1),
            fractions(50728, 5, &white, 10),
            (50778, 3, 1, vec![21, 0]),
        ]
    };
    let sorted = |mut fields: Vec<Field>| {
        fields.sort_by_key(|field| field.0);
        fields
    };
    // Where things lie follows from how long the directories are, which does not change with it.
    let (first, second) = (jpeg.or(sensor).expect("a picture"), jpeg.and(sensor));
    let build = |places: [usize; 3]| {
        let [behind, content, more] = places;
        let mut fields = image(first, content, jpeg.is_none());
        fields.extend(camera());
        fields.extend(second.map(|_| number(330, u32::try_from(behind).expect("small"))));
        let main = directory(HEAD, sorted(fields));
        let other = second.map_or_else(Vec::new, |second| directory(behind, image(second, more, true)));
        (main, other)
    };
    let (main, other) = build([0; 3]);
    let behind = HEAD + main.len();
    let content = behind + other.len();
    let (main, other) = build([behind, content, content + first.len()]);
    let head = [b"II*\0".as_slice(), &8_u32.to_le_bytes()].concat();
    [&head, &main, &other, first, second.unwrap_or_default()].concat()
}
