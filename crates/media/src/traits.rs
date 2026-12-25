//! What kind of photo a photo is, as far as its file says so. Nothing is guessed from the picture or its shape: a photo
//! that is missing among the panoramas is better than a wrong one there.

use std::path::Path;

use serde_json::{Map, Value};

use crate::Media;
use crate::error::Error;
use crate::files::regular_file;
use crate::metadata::Tags;
use crate::motion::samsung_blocks;

/// A photo can be several of them, such as a panorama taken with the front camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Trait {
    /// Taken with the front camera of a phone.
    Selfie,
    /// Put together from several frames, photo spheres among them.
    Panorama,
    Screenshot,
}

/// The blocks `Front_Cam_Selfie_Info` (0x0910) and `Panorama_Shot_Info` (0x08e0) of Samsung's trailer, which exiftool does
/// not report.
const SAMSUNG_BLOCKS: [([u8; 4], Trait); 2] =
    [([0, 0, 0x10, 0x09], Trait::Selfie), ([0, 0, 0xe0, 0x08], Trait::Panorama)];

/// `CameraType` of Apple's maker notes for the front camera.
const APPLE_FRONT: u64 = 6;
/// What iPhones write into `CustomRendered` of a panorama. Other cameras give the value other meanings.
const APPLE_PANORAMA: u64 = 6;
const GOOGLE_PANORAMA: &str = "com.google.android.apps.camera.gallery.specialtype.SpecialType-PANORAMA";

const SCREENSHOT_NAMES: &[&str] = &["screenshot", "screen shot", "bildschirmfoto"];

impl Media {
    /// What the photo at `path` is. `metadata` is what exiftool reported for it and `filename` its name on the device;
    /// the file is opened only when it comes from a Samsung camera.
    pub async fn traits(
        &self,
        path: &Path,
        metadata: &Map<String, Value>,
        filename: Option<&str>,
    ) -> Result<Vec<Trait>, Error> {
        let tags = Tags::new(metadata);
        if !is_image(&tags) {
            return Ok(Vec::new());
        }
        let mut traits = reported(&tags, filename);
        if made_by(&tags, "samsung") {
            let found = samsung_blocks(regular_file(path).await?, SAMSUNG_BLOCKS.map(|(block, _)| block)).await?;
            let found = SAMSUNG_BLOCKS.iter().zip(found).filter_map(|((_, kind), found)| found.then_some(*kind));
            traits.extend(found);
            traits.sort_unstable();
            traits.dedup();
        }
        Ok(traits)
    }
}

fn reported(tags: &Tags, filename: Option<&str>) -> Vec<Trait> {
    [
        (is_selfie(tags), Trait::Selfie),
        (is_panorama(tags), Trait::Panorama),
        (is_screenshot(tags, filename), Trait::Screenshot),
    ]
    .into_iter()
    .filter_map(|(is, kind)| is.then_some(kind))
    .collect()
}

fn is_image(tags: &Tags) -> bool {
    tags.string(&["File:MIMEType"]).is_some_and(|mime_type| mime_type.starts_with("image/"))
}

fn made_by(tags: &Tags, make: &str) -> bool {
    tags.string(&["IFD0:Make", "*:Make"]).is_some_and(|name| name.eq_ignore_ascii_case(make))
}

fn is_selfie(tags: &Tags) -> bool {
    let lens = tags.string(&["ExifIFD:LensModel", "*:LensModel"]).unwrap_or_default().to_lowercase();
    // "iPhone 15 front camera 2.69mm f/1.9", "iPhone 12 front TrueDepth camera 2.71mm f/2.2".
    lens.contains("front camera")
        || lens.contains("front truedepth camera")
        || tags.integer(&["Apple:CameraType"]) == Some(APPLE_FRONT)
}

fn is_panorama(tags: &Tags) -> bool {
    let positive = |key| tags.number(&[key]).is_some_and(|value| value > 0.0);
    (made_by(tags, "apple") && tags.integer(&["ExifIFD:CustomRendered"]) == Some(APPLE_PANORAMA))
        || tags.string(&["XMP-GPano:ProjectionType"]).is_some()
        || tags.list("SpecialTypeID").iter().any(|kind| kind.as_str() == Some(GOOGLE_PANORAMA))
        || tags.is_true("XMP-aux:IsMergedPanorama")
        // Sony and Fujifilm write these for the panoramas they make in the camera only.
        || positive("Sony:PanoramaFullWidth")
        || positive("FujiFilm:PanoramaAngle")
}

/// iOS and macOS say so. Android does not, which leaves the name, unless a camera took the picture.
fn is_screenshot(tags: &Tags, filename: Option<&str>) -> bool {
    let commented = tags.string(&["ExifIFD:UserComment", "XMP-exif:UserComment"]).as_deref() == Some("Screenshot");
    let camera = tags.string(&["*:Make", "*:Model", "*:LensModel"]).is_some();
    commented || (!camera && filename.is_some_and(names_screenshot))
}

/// Whether a system names its screenshots so: the word, and then nothing or when it was taken or its number.
fn names_screenshot(filename: &str) -> bool {
    let name = filename.to_lowercase();
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
    SCREENSHOT_NAMES.iter().filter_map(|word| stem.strip_prefix(word)).any(|rest| {
        let after = rest.trim_start_matches([' ', '_', '-', '(']);
        let parted = after.len() < rest.len();
        let after = ["from ", "vom "].iter().find_map(|word| after.strip_prefix(word)).unwrap_or(after);
        rest.is_empty() || (parted && after.starts_with(|c: char| c.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn traits(mut metadata: Value, filename: Option<&str>) -> Vec<Trait> {
        let metadata = metadata.as_object_mut().expect("the sample is an object");
        reported(&Tags::new(metadata), filename)
    }

    fn of(metadata: Value) -> Vec<Trait> {
        traits(metadata, None)
    }

    #[test]
    fn selfies_come_from_a_front_camera() {
        for lens in [
            "iPhone 15 front camera 2.69mm f/1.9",
            "iPhone 12 front TrueDepth camera 2.71mm f/2.2",
            "iPhone 17 Pro Max Front Camera 2.69mm f/1.9",
        ] {
            assert_eq!(of(json!({ "ExifIFD:LensModel": lens })), [Trait::Selfie], "{lens}");
        }
        assert_eq!(of(json!({ "Apple:CameraType": 6 })), [Trait::Selfie]);
        for lens in
            ["iPhone 15 Pro back triple camera 6.765mm f/1.78", "Pixel 8 Pro back camera 6.9mm f/1.68", "Front 35mm"]
        {
            assert_eq!(of(json!({ "ExifIFD:LensModel": lens })), [], "{lens}");
        }
        for camera_type in [0, 1] {
            assert_eq!(of(json!({ "Apple:CameraType": camera_type })), []);
        }
    }

    #[test]
    fn panoramas_are_those_a_camera_or_a_program_put_together() {
        for tags in [
            json!({ "IFD0:Make": "Apple", "ExifIFD:CustomRendered": 6 }),
            json!({ "XMP-GPano:ProjectionType": "equirectangular" }),
            json!({ "XMP-GPano:ProjectionType": "cylindrical" }),
            json!({ "XMP-GCamera:SpecialTypeID": GOOGLE_PANORAMA }),
            json!({ "XMP-GCamera:SpecialTypeID": ["another", GOOGLE_PANORAMA] }),
            json!({ "XMP-aux:IsMergedPanorama": true }),
            json!({ "XMP-aux:IsMergedPanorama": "True" }),
            json!({ "Sony:PanoramaFullWidth": 8192 }),
            json!({ "FujiFilm:PanoramaAngle": 180 }),
        ] {
            assert_eq!(of(tags.clone()), [Trait::Panorama], "{tags}");
        }
    }

    #[test]
    fn a_wide_photo_or_a_frame_of_a_panorama_is_none() {
        for tags in [
            json!({ "Composite:ImageSize": "16000 3000" }),
            json!({ "ExifIFD:CustomRendered": 6 }),
            json!({ "IFD0:Make": "SONY", "ExifIFD:CustomRendered": 6 }),
            json!({ "IFD0:Make": "Apple", "ExifIFD:CustomRendered": 8 }),
            json!({ "XMP-GCamera:SpecialTypeID": "com.google.android.apps.camera.gallery.specialtype.SpecialType-PORTRAIT" }),
            json!({ "XMP-aux:IsMergedPanorama": false }),
            json!({ "XMP-aux:IsMergedPanorama": "False" }),
            json!({ "Sony:PanoramaFullWidth": 0 }),
            json!({ "FujiFilm:PanoramaAngle": 0 }),
            json!({ "Olympus:PanoramaMode": "3 1", "Canon:PanoramaFrameNumber": 2 }),
        ] {
            assert_eq!(of(tags.clone()), [], "{tags}");
        }
    }

    #[test]
    fn a_photo_can_be_several_things() {
        let front = json!({
            "IFD0:Make": "Apple", "ExifIFD:CustomRendered": 6, "ExifIFD:LensModel": "iPhone 15 front camera 2.69mm f/1.9",
        });
        assert_eq!(of(front), [Trait::Selfie, Trait::Panorama]);
    }

    #[test]
    fn apple_calls_a_screenshot_one() {
        assert_eq!(of(json!({ "ExifIFD:UserComment": "Screenshot" })), [Trait::Screenshot]);
        assert_eq!(of(json!({ "XMP-exif:UserComment": "Screenshot", "IFD0:Make": "Apple" })), [Trait::Screenshot]);
        assert_eq!(of(json!({ "ExifIFD:UserComment": "a screenshot I like" })), []);
    }

    #[test]
    fn others_only_name_it_so() {
        for name in [
            "Screenshot_20240714-194207.png",
            "Screenshot_20240714_194207_Chrome.jpg",
            "Screenshot 2024-07-14 at 19.42.07.png",
            "Screenshot from 2024-07-14 19-42-07.png",
            "Screenshot (12).png",
            "Screenshot-1.png",
            "screenshot.png",
            "Screen Shot 2020-01-02 at 10.11.12.png",
            "Bildschirmfoto 2024-07-14 um 19.42.07.png",
            "Bildschirmfoto vom 2024-07-14 19-42-07.png",
        ] {
            assert_eq!(traits(json!({}), Some(name)), [Trait::Screenshot], "{name}");
        }
        for name in [
            "IMG_1234.PNG",
            "Screenshots.png",
            "Screenshot of the plan.png",
            "Screenshot_final.png",
            "Screenshot20240714.png",
            "My Screenshot 2024-07-14.png",
            "Screenplay 1.png",
            "Bildschirm 1.png",
            ".png",
            "",
        ] {
            assert_eq!(traits(json!({}), Some(name)), [], "{name}");
        }
    }

    #[test]
    fn a_name_does_not_make_a_photo_a_screenshot() {
        for tag in ["IFD0:Make", "IFD0:Model", "ExifIFD:LensModel"] {
            assert_eq!(traits(json!({ tag: "Camera" }), Some("Screenshot_20240714-194207.jpg")), [], "{tag}");
        }
    }
}
