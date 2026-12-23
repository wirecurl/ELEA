//! The XMP packet in a DNG file, which presets for phones come in. The picture in it is not read.

/// The tag that holds the XMP packet.
const XMP: u16 = 700;
/// The field types of bytes: `BYTE` and `UNDEFINED`.
const BYTES: [u16; 2] = [1, 7];

/// The bytes of the XMP packet in the first directory of a TIFF file.
pub fn xmp(file: &[u8]) -> Option<&[u8]> {
    let little = match file.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let short = |at: usize| -> Option<u16> {
        let bytes = file.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) })
    };
    let long = |at: usize| -> Option<usize> {
        let bytes = file.get(at..at.checked_add(4)?)?.try_into().ok()?;
        usize::try_from(if little { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) }).ok()
    };
    if short(2)? != 42 {
        return None;
    }
    let directory = long(4)?;
    let entries = usize::from(short(directory)?);
    let entry = (0..entries)
        .map(|index| directory + 2 + 12 * index)
        .find(|entry| short(*entry) == Some(XMP) && short(entry + 2).is_some_and(|kind| BYTES.contains(&kind)))?;
    let (length, start) = (long(entry + 4)?, long(entry + 8)?);
    file.get(start..start.checked_add(length)?)
}
