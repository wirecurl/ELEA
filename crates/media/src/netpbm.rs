//! Reading the binary PGM and PPM images vips writes to standard output.

/// An 8-bit image with one (grey) or three (RGB) channels per pixel.
#[derive(Debug, PartialEq)]
pub(crate) struct Pixels {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    pub data: Vec<u8>,
}

impl Pixels {
    pub fn rgba(&self) -> Vec<u8> {
        self.data
            .chunks_exact(self.channels)
            .flat_map(|pixel| match *pixel {
                [r, g, b] => [r, g, b, u8::MAX],
                [grey, ..] => [grey, grey, grey, u8::MAX],
                [] => [0, 0, 0, u8::MAX],
            })
            .collect()
    }

    /// Luma by ITU-R BT.601, the weighting vips and most hashes use.
    pub fn grey(&self) -> Vec<u8> {
        self.data
            .chunks_exact(self.channels)
            .map(|pixel| match *pixel {
                [r, g, b] => {
                    let luma = (299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) + 500) / 1000;
                    u8::try_from(luma).unwrap_or(u8::MAX)
                }
                [grey, ..] => grey,
                [] => 0,
            })
            .collect()
    }
}

/// Parses a binary PGM (`P5`) or PPM (`P6`) with a maximum value of 255.
pub(crate) fn parse(bytes: &[u8]) -> Option<Pixels> {
    let channels = match bytes.get(..2)? {
        b"P5" => 1,
        b"P6" => 3,
        _ => return None,
    };
    let mut rest = &bytes[2..];
    let mut fields = [0usize; 3];
    for field in &mut fields {
        rest = skip_space_and_comments(rest);
        let length = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
        *field = std::str::from_utf8(&rest[..length]).ok()?.parse().ok()?;
        rest = &rest[length..];
    }
    let [width, height, max] = fields;
    // Exactly one whitespace byte separates the header from the pixels.
    let (separator, data) = rest.split_first()?;
    if max != 255 || width == 0 || height == 0 || !separator.is_ascii_whitespace() {
        return None;
    }
    if data.len() != width.checked_mul(height)?.checked_mul(channels)? {
        return None;
    }
    Some(Pixels { width, height, channels, data: data.to_vec() })
}

fn skip_space_and_comments(mut bytes: &[u8]) -> &[u8] {
    loop {
        match bytes.first() {
            Some(byte) if byte.is_ascii_whitespace() => bytes = &bytes[1..],
            Some(b'#') => {
                let end = bytes.iter().position(|&byte| byte == b'\n').unwrap_or(bytes.len());
                bytes = &bytes[end..];
            }
            _ => return bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_grey_and_colour_with_comments() {
        let grey = parse(b"P5\n#vips2ppm - 2026\n2 1\n255\n\x00\xff").expect("a valid PGM");
        assert_eq!(grey, Pixels { width: 2, height: 1, channels: 1, data: vec![0, 255] });
        assert_eq!(grey.rgba(), vec![0, 0, 0, 255, 255, 255, 255, 255]);

        let colour = parse(b"P6 1 2 255\n\xff\x00\x00\x00\x00\xff").expect("a valid PPM");
        assert_eq!(colour.rgba(), vec![255, 0, 0, 255, 0, 0, 255, 255]);
        assert_eq!(colour.grey(), vec![76, 29]);
    }

    #[test]
    fn rejects_what_it_cannot_read() {
        for bad in [
            &b""[..],
            b"P4\n1 1\n255\n\x00",
            b"P5\n1 1\n65535\n\x00\x00",
            b"P5\n0 1\n255\n",
            b"P5\n2 2\n255\n\x00",
            b"P5\n1 1\n255\n\x00\x00",
            b"P5\n1 1\n255",
            b"P5\nx 1\n255\n\x00",
            b"P6\n99999999999 99999999999\n255\n",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }
}
