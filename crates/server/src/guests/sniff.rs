//! Which files of guests the server opens, told from their first bytes alone: what phones and cameras write and
//! browsers show. Everything else, RAW and other formats with rarely used decoders above all, is turned away unopened.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use elea_media::MediaKind;

/// How much of a file tells what it is.
const HEAD: u64 = 12;

const STILLS: [&[u8; 4]; 8] = [b"heic", b"heix", b"heim", b"heis", b"mif1", b"msf1", b"avif", b"avis"];
const FILMS: [&[u8; 4]; 11] =
    [b"isom", b"avc1", b"hvc1", b"hev1", b"qt  ", b"mmp4", b"MSNV", b"XAVC", b"dash", b"M4V ", b"M4VH"];
/// The beginnings of brands that count up, such as `mp41` and `mp42`.
const FILM_FAMILIES: [&[u8; 3]; 4] = [b"iso", b"mp4", b"3gp", b"3g2"];

pub async fn file(path: &Path) -> io::Result<Option<MediaKind>> {
    let path = path.to_owned();
    let head = tokio::task::spawn_blocking(move || {
        let mut head = Vec::new();
        File::open(path)?.take(HEAD).read_to_end(&mut head)?;
        Ok::<_, io::Error>(head)
    });
    Ok(kind_of(&head.await.map_err(io::Error::other)??))
}

fn kind_of(head: &[u8]) -> Option<MediaKind> {
    if head.starts_with(b"\xff\xd8\xff")
        || head.starts_with(b"\x89PNG\r\n\x1a\n")
        || head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP")
    {
        return Some(MediaKind::Image);
    }
    if head.get(4..8) != Some(b"ftyp") {
        return None;
    }
    let brand = head.get(8..12)?;
    if STILLS.iter().any(|still| still.as_slice() == brand) {
        Some(MediaKind::Image)
    } else if FILMS.iter().any(|film| film.as_slice() == brand)
        || FILM_FAMILIES.iter().any(|family| brand.starts_with(*family))
    {
        Some(MediaKind::Video)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use elea_media::MediaKind::{Image, Video};

    use super::kind_of;

    #[test]
    fn opens_what_phones_and_cameras_write() {
        for head in [&b"\xff\xd8\xff\xe1\0\x10Exif\0\0"[..], b"\x89PNG\r\n\x1a\n\0\0\0\x0d", b"RIFF\x24\0\0\0WEBP"] {
            assert_eq!(kind_of(head), Some(Image), "{head:?}");
        }
        for brand in ["heic", "heix", "mif1", "avif"] {
            assert_eq!(kind_of(format!("\0\0\0\x18ftyp{brand}").as_bytes()), Some(Image), "{brand}");
        }
        for brand in ["qt  ", "isom", "iso6", "mp42", "3gp5", "hvc1", "M4V "] {
            assert_eq!(kind_of(format!("\0\0\0\x18ftyp{brand}").as_bytes()), Some(Video), "{brand}");
        }
    }

    #[test]
    fn turns_everything_else_away() {
        for head in [
            &b""[..],
            b"\xff\xd8",
            b"GIF89a",
            b"II*\0",
            b"MM\0*",
            b"BM",
            b"RIFF\x24\0\0\0AVI ",
            b"\0\0\0\x18ftypcrx ",
            b"\0\0\0\x18ftypM4A ",
            b"\0\0\0\x18ftyp",
            b"\0\0\0\x18ftypjxl ",
            b"\0\0\0\x0cJXL \r\n\x87\n",
            b"\x1a\x45\xdf\xa3",
            b"<svg xmlns=",
            b"%PDF-1.7",
            b"#EXTM3U\nhttp",
            b"push graphic",
            b"PK\x03\x04",
        ] {
            assert_eq!(kind_of(head), None, "{head:?}");
        }
    }
}
