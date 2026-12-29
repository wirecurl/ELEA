//! A camera file made from scratch, also for the tests of the server.

/// A DNG that holds `sensor`, the 16-bit values behind a colour filter array, or nothing but a JPEG as its preview.
pub fn dng(width: u16, height: u16, orientation: u32, sensor: bool, image: &[u8]) -> Vec<u8> {
    let (columns, rows) = (u32::from(width), u32::from(height));
    let number = |tag: u16, value: u32| (tag, 4_u16, 1_u32, value.to_le_bytes().to_vec());
    let bytes =
        |tag: u16, kind: u16, bytes: &[u8]| (tag, kind, u32::try_from(bytes.len()).expect("few"), bytes.to_vec());
    let fractions = |tag: u16, kind: u16, values: &[u32]| {
        let bytes = values.iter().flat_map(|value| [value.to_le_bytes(), 1_u32.to_le_bytes()].concat()).collect();
        (tag, kind, u32::try_from(values.len()).expect("few"), bytes)
    };
    // The position of the image, where the zero is, is filled in once it is known.
    let mut fields = [
        number(254, u32::from(!sensor)),
        number(256, columns),
        number(257, rows),
        number(258, 16),
        number(259, if sensor { 1 } else { 7 }),
        number(262, 32803),
        bytes(271, 2, b"Elea\0"),
        bytes(272, 2, b"Test\0"),
        number(273, 0),
        number(274, orientation),
        number(277, 1),
        number(278, rows),
        number(279, u32::try_from(image.len()).expect("small")),
        (33421, 3, 2, [2, 0, 2, 0].to_vec()),
        bytes(33422, 1, &[0, 1, 1, 2]),
        bytes(50706, 1, &[1, 4, 0, 0]),
        bytes(50708, 2, b"Elea Test\0"),
        number(50717, 0xffff),
        fractions(50721, 10, &[1, 0, 0, 0, 1, 0, 0, 0, 1]),
        fractions(50728, 5, &[1, 1, 1]),
        (50778, 3, 1, vec![21, 0]),
    ];
    let behind = 8 + 2 + 12 * u32::try_from(fields.len()).expect("few") + 4;
    let long: usize = fields.iter().map(|field| field.3.len()).filter(|&length| length > 4).sum();
    fields[8].3 = (behind + u32::try_from(long).expect("small")).to_le_bytes().to_vec();
    let mut file = [b"II*\0".as_slice(), &8_u32.to_le_bytes()].concat();
    let mut more = Vec::new();
    file.extend(u16::try_from(fields.len()).expect("few").to_le_bytes());
    for (tag, kind, count, mut value) in fields {
        file.extend([tag.to_le_bytes(), kind.to_le_bytes()].concat());
        file.extend(count.to_le_bytes());
        if value.len() > 4 {
            file.extend((behind + u32::try_from(more.len()).expect("small")).to_le_bytes());
            more.extend(value);
        } else {
            value.resize(4, 0);
            file.extend(value);
        }
    }
    file.extend([0; 4]);
    [&file, &more, image].concat()
}
