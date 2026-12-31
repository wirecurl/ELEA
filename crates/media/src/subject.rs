//! The map of the subject of a photo, as it is stored.

use std::io::Cursor;

use elea_color::Subject;
use png::{BitDepth, ColorType, Decoder};

/// Reads the PNG of a map, which has 8 bits of grey per cell; `None` for anything else.
#[must_use]
pub fn read_subject(map: &[u8]) -> Option<Subject> {
    let mut reader = Decoder::new(Cursor::new(map)).read_info().ok()?;
    let size = reader.info().size();
    if reader.output_color_type() != (ColorType::Grayscale, BitDepth::Eight) || !Subject::is_size(size) {
        return None;
    }
    let mut cells = vec![0; reader.output_buffer_size()?];
    reader.next_frame(&mut cells).ok()?;
    // Whatever is damaged behind the picture says that the picture may be, too.
    reader.finish().ok()?;
    Subject::new(size, cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded((width, height): (u32, u32), color: ColorType, depth: BitDepth, cells: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        encoder.write_header().expect("a header").write_image_data(cells).expect("a picture");
        bytes
    }

    #[test]
    fn a_map_is_read_cell_by_cell() {
        let grey = |size, cells: &[u8]| encoded(size, ColorType::Grayscale, BitDepth::Eight, cells);
        for (size, cells) in [((3, 2), vec![0, 127, 255, 1, 128, 254]), ((1, 1), vec![9]), ((1024, 1), vec![7; 1024])] {
            assert_eq!(read_subject(&grey(size, &cells)), Subject::new(size, cells), "{size:?}");
        }
    }

    #[test]
    fn what_is_no_map_or_a_damaged_one_is_none() {
        let map =
            encoded((40, 30), ColorType::Grayscale, BitDepth::Eight, &(0..240).cycle().take(1200).collect::<Vec<_>>());
        assert!(read_subject(&map).is_some());
        for end in 0..map.len() {
            assert_eq!(read_subject(&map[..end]), None, "cut after {end} of {} bytes", map.len());
        }
        for at in 0..map.len() {
            let mut bent = map.clone();
            bent[at] ^= 0x20;
            assert_eq!(read_subject(&bent), None, "byte {at}");
        }
        for (color, depth, bytes) in [
            (ColorType::Rgb, BitDepth::Eight, 12),
            (ColorType::GrayscaleAlpha, BitDepth::Eight, 8),
            (ColorType::Grayscale, BitDepth::Sixteen, 8),
            (ColorType::Grayscale, BitDepth::One, 2),
        ] {
            assert_eq!(read_subject(&encoded((2, 2), color, depth, &vec![0; bytes])), None, "{color:?} {depth:?}");
        }
        let large = encoded((1025, 1), ColorType::Grayscale, BitDepth::Eight, &[0; 1025]);
        assert_eq!(read_subject(&large), None);
        assert_eq!(read_subject(b""), None);
    }
}
