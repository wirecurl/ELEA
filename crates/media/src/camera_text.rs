//! What cameras write into the description of every photo.

/// Each is known from real files. What somebody might write as well, such as a bare brand, stays out.
const TEXTS: [&str; 19] = [
    "DCF 1.0",
    "default",
    "DIGITAL CAMERA",
    "EPSON DSC picture",
    "Exif JPEG",
    "Exif_JPEG_PICTURE",
    "GE DIGITAL CAMERA",
    "JENOPTIK DIGITAL CAMERA",
    "KODAK Digital Still Camera",
    "KONICA MINOLTA DIGITAL CAMERA",
    "MINOLTA DIGITAL CAMERA",
    "Minolta DSC",
    "OLYMPUS DIGITAL CAMERA",
    "SAMSUNG CAMERA PICTURES",
    "SAMSUNG CSC",
    "SAMSUNG DIGITAL CAMERA",
    "SANYO DIGITAL CAMERA",
    "SONY DSC",
    "TRAVELER DIGITAL CAMERA",
];

/// Whether the whole of `text` is what a camera writes into every photo by itself, so that it says nothing about one.
#[must_use]
pub fn is_camera_text(text: &str) -> bool {
    let text = text.trim_matches(|c: char| c.is_whitespace() || c.is_control());
    TEXTS.iter().any(|written| written.eq_ignore_ascii_case(text)) || is_place_on_card(text)
}

/// Where the camera put the photo, as action cameras and drones write it: `DCIM\100GOPRO` or `DCIM\101MEDIA\DJI_0284.JPG`.
fn is_place_on_card(text: &str) -> bool {
    let mut parts = text.split(['\\', '/']).filter(|part| !part.is_empty());
    let is_card = parts.next().is_some_and(|part| part.eq_ignore_ascii_case("DCIM"));
    is_card && parts.next().is_some_and(is_camera_folder) && !parts.any(|part| part.contains(char::is_whitespace))
}

/// Three digits and five letters or digits, as the standard for camera cards (DCF) names folders.
fn is_camera_folder(name: &str) -> bool {
    name.len() == 8
        && name.bytes().take(3).all(|byte| byte.is_ascii_digit())
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::is_camera_text;

    #[test]
    fn what_cameras_write_by_themselves_is_known_in_any_case_and_with_space_around() {
        for text in [
            "OLYMPUS DIGITAL CAMERA",
            "OLYMPUS DIGITAL CAMERA         ",
            " Olympus Digital Camera\n",
            "SONY DSC\0",
            "konica minolta digital camera",
            "DIGITAL CAMERA",
            "DCIM\\100GOPRO",
            "DCIM\\100GOPRO\\GOPR0042.JPG",
            "/DCIM/100GOPRO/123.JPG",
            "DCIM\\101MEDIA\\DJI_0284.JPG",
            "dcim\\100_PANA\\",
        ] {
            assert!(is_camera_text(text), "{text:?}");
        }
    }

    #[test]
    fn what_somebody_wrote_is_not_taken_for_it() {
        for text in [
            "",
            "My first OLYMPUS DIGITAL CAMERA",
            "OLYMPUS DIGITAL CAMERA, bought 2004",
            "Olympus",
            "DCIM",
            "DCIM\\Holiday",
            "DCIM\\100GOPROS",
            "DCIM\\ABCGOPRO",
            "DCIM\\100GOPRO on the old card",
            "DCIM\\100GOPRO\\GOPR0042.JPG is the best one",
            "Holiday\\100GOPRO",
            "100GOPRO",
        ] {
            assert!(!is_camera_text(text), "{text:?}");
        }
    }
}
