//! The fields Elea uses, parsed from exiftool's JSON.

use std::time::Duration;

use serde_json::{Map, Value};

use crate::capture_time::{CaptureTime, capture_time};
use crate::error::Error;

/// Metadata of one file: everything exiftool reports, and the fields parsed from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Metadata {
    /// exiftool's JSON object for the file, with family 1 group names (`"ExifIFD:DateTimeOriginal"`)
    /// and numeric values. Kept so [`parse`] can run again later without the file.
    pub raw: Map<String, Value>,
    pub parsed: Parsed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub kind: MediaKind,
    pub mime_type: String,
    /// Width as displayed, with the orientation applied.
    pub width: Option<u32>,
    /// Height as displayed, with the orientation applied.
    pub height: Option<u32>,
    pub orientation: Orientation,
    pub capture_time: Option<CaptureTime>,
    pub gps: Option<Gps>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub serial_number: Option<String>,
    pub lens: Option<String>,
    pub exposure: Exposure,
    /// The camera's running number for the image, where it writes one.
    pub image_number: Option<String>,
    pub image_unique_id: Option<String>,
    /// Apple's content identifier, the same in a Live Photo's photo and its video.
    pub live_photo_id: Option<String>,
    pub burst_id: Option<String>,
    /// A camera RAW format (including DNG).
    pub camera_raw: bool,
    pub video: Option<VideoFields>,
}

impl Parsed {
    /// Whether the metadata names a camera, the fallback for "camera photo" when the device does
    /// not report how an asset was made.
    #[must_use]
    pub fn names_camera(&self) -> bool {
        self.make.is_some() || self.model.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gps {
    pub latitude: f64,
    pub longitude: f64,
    /// Metres above sea level.
    pub altitude: Option<f64>,
}

/// How a photo was exposed, each setting when the camera wrote a positive value.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Exposure {
    pub iso: Option<u32>,
    pub f_number: Option<f64>,
    /// The shutter speed in seconds.
    pub exposure_time: Option<f64>,
    /// The real focal length in millimetres, not the 35 mm equivalent.
    pub focal_length: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VideoFields {
    pub duration: Option<Duration>,
    /// The codec as the container names it, for example `avc1` or `hvc1`.
    pub codec: Option<String>,
    pub frame_rate: Option<f64>,
}

/// EXIF orientation: how the stored pixels are turned for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    #[default]
    Normal,
    FlipHorizontal,
    Rotate180,
    FlipVertical,
    Transpose,
    /// Turned 90 degrees clockwise for display.
    Rotate90,
    Transverse,
    /// Turned 270 degrees clockwise for display.
    Rotate270,
}

impl Orientation {
    /// From the EXIF value 1 to 8.
    #[must_use]
    pub fn from_exif(value: u64) -> Option<Self> {
        Some(match value {
            1 => Self::Normal,
            2 => Self::FlipHorizontal,
            3 => Self::Rotate180,
            4 => Self::FlipVertical,
            5 => Self::Transpose,
            6 => Self::Rotate90,
            7 => Self::Transverse,
            8 => Self::Rotate270,
            _ => return None,
        })
    }

    #[must_use]
    pub fn exif(self) -> u8 {
        match self {
            Self::Normal => 1,
            Self::FlipHorizontal => 2,
            Self::Rotate180 => 3,
            Self::FlipVertical => 4,
            Self::Transpose => 5,
            Self::Rotate90 => 6,
            Self::Transverse => 7,
            Self::Rotate270 => 8,
        }
    }

    /// From a clockwise rotation in degrees, as videos state it. Only quarter turns are valid.
    #[must_use]
    pub fn from_rotation(degrees: i64) -> Option<Self> {
        match degrees.rem_euclid(360) {
            0 => Some(Self::Normal),
            90 => Some(Self::Rotate90),
            180 => Some(Self::Rotate180),
            270 => Some(Self::Rotate270),
            _ => None,
        }
    }

    /// Whether width and height trade places for display.
    #[must_use]
    pub fn swaps_dimensions(self) -> bool {
        matches!(self, Self::Transpose | Self::Rotate90 | Self::Transverse | Self::Rotate270)
    }
}

/// File types exiftool reports for camera RAW formats.
const RAW_TYPES: &[&str] = &[
    "3FR", "ARI", "ARW", "CR2", "CR3", "CRW", "DCR", "DNG", "ERF", "FFF", "GPR", "IIQ", "K25", "KDC", "MEF", "MOS",
    "MRW", "NEF", "NRW", "ORF", "ORI", "PEF", "RAF", "RAW", "RW2", "RWL", "SR2", "SRF", "SRW", "X3F",
];

/// Parses the fields Elea uses from exiftool's JSON object for one file.
///
/// Fails with [`Error::Unsupported`] when the file is neither an image nor a video.
pub fn parse(raw: &Map<String, Value>) -> Result<Parsed, Error> {
    let tags = Tags::new(raw);
    let mime_type = tags.string(&["File:MIMEType"]).unwrap_or_default();
    let kind = match mime_type.split('/').next() {
        Some("image") => MediaKind::Image,
        Some("video") => MediaKind::Video,
        _ => return Err(Error::Unsupported { mime_type }),
    };
    let camera_raw = tags.string(&["File:FileType"]).is_some_and(|file_type| RAW_TYPES.contains(&file_type.as_str()));
    let track = tags.video_track();
    let track_key = |tag: &str| track.map(|group| format!("{group}:{tag}")).unwrap_or_default();

    let (stored_width, stored_height, orientation) = match kind {
        MediaKind::Image => {
            let stored = tags
                .size(&["Composite:ImageSize"])
                .or_else(|| Some((tags.integer(&["File:ImageWidth"])?, tags.integer(&["File:ImageHeight"])?)));
            let (width, height) =
                stored.map(|stored| tags.cropped(stored).filter(|_| camera_raw).unwrap_or(stored)).unzip();
            let orientation = tags.integer(&["IFD0:Orientation", "*:Orientation"]).and_then(Orientation::from_exif);
            (width, height, orientation)
        }
        MediaKind::Video => {
            let (width, height) = tags
                .integer(&[&track_key("ImageWidth")])
                .zip(tags.integer(&[&track_key("ImageHeight")]))
                .or_else(|| tags.size(&["Composite:ImageSize"]))
                .unzip();
            let orientation =
                tags.integer(&["Composite:Rotation", &track_key("Rotation")]).and_then(Orientation::from_rotation);
            (width, height, orientation)
        }
    };
    let orientation = orientation.unwrap_or_default();
    let (width, height) =
        if orientation.swaps_dimensions() { (stored_height, stored_width) } else { (stored_width, stored_height) };

    let gps = gps(&tags);
    let video = (kind == MediaKind::Video).then(|| VideoFields {
        duration: tags
            .number(&["QuickTime:Duration", "*:Duration"])
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok()),
        codec: tags.string(&[&track_key("CompressorID"), "*:CompressorID", "*:VideoCodec"]),
        frame_rate: tags
            .number(&[&track_key("VideoFrameRate"), "*:VideoFrameRate", "*:FrameRate"])
            .filter(|rate| rate.is_finite() && *rate > 0.0),
    });

    Ok(Parsed {
        kind,
        width,
        height,
        orientation,
        capture_time: capture_time(&tags, gps.as_ref()),
        gps,
        make: tags.string(&["IFD0:Make", "*:Make"]),
        model: tags.string(&["IFD0:Model", "*:Model"]),
        serial_number: tags.string(&["ExifIFD:SerialNumber", "*:SerialNumber", "*:InternalSerialNumber"]),
        lens: tags.text(&["ExifIFD:LensModel", "*:LensModel", "*:LensID"]),
        exposure: exposure(&tags),
        image_number: tags.string(&["*:ImageNumber", "*:FileNumber", "*:ShutterCount"]),
        image_unique_id: tags.string(&["ExifIFD:ImageUniqueID", "*:ImageUniqueID"]),
        live_photo_id: tags.string(&["*:ContentIdentifier"]),
        burst_id: tags.string(&["*:BurstUUID", "*:BurstID"]),
        camera_raw,
        video,
        mime_type,
    })
}

fn exposure(tags: &Tags) -> Exposure {
    let positive = |keys: &[&str]| tags.number(keys).filter(|value| value.is_finite() && *value > 0.0);
    Exposure {
        iso: tags.integer(&["ExifIFD:ISO", "*:ISO"]).filter(|iso| *iso > 0),
        f_number: positive(&["ExifIFD:FNumber", "*:FNumber", "Composite:Aperture"]),
        exposure_time: positive(&["ExifIFD:ExposureTime", "*:ExposureTime", "Composite:ShutterSpeed"]),
        focal_length: positive(&["ExifIFD:FocalLength", "*:FocalLength"]),
    }
}

pub(crate) fn gps(tags: &Tags) -> Option<Gps> {
    let signed = |value: &str, reference: &str, negative: char| {
        let magnitude = tags.number(&[value])?;
        let negative = tags.string(&[reference]).is_some_and(|text| text.starts_with(negative));
        Some(if negative { -magnitude } else { magnitude })
    };
    let latitude =
        tags.number(&["Composite:GPSLatitude"]).or_else(|| signed("GPS:GPSLatitude", "GPS:GPSLatitudeRef", 'S'))?;
    let longitude =
        tags.number(&["Composite:GPSLongitude"]).or_else(|| signed("GPS:GPSLongitude", "GPS:GPSLongitudeRef", 'W'))?;
    // Receivers without a fix often write exactly 0, 0.
    let valid = latitude.is_finite()
        && longitude.is_finite()
        && (-90.0..=90.0).contains(&latitude)
        && (-180.0..=180.0).contains(&longitude)
        && !(latitude == 0.0 && longitude == 0.0);
    let altitude = tags
        .number(&["Composite:GPSAltitude"])
        .or_else(|| signed("GPS:GPSAltitude", "GPS:GPSAltitudeRef", '1'))
        .filter(|altitude| altitude.is_finite());
    valid.then_some(Gps { latitude, longitude, altitude })
}

/// Lookup in exiftool's JSON object. A key is `Group:Tag`, or `*:Tag` for the tag in any group;
/// keys are tried in order.
pub(crate) struct Tags<'a>(&'a Map<String, Value>);

impl<'a> Tags<'a> {
    pub fn new(raw: &'a Map<String, Value>) -> Self {
        Self(raw)
    }

    /// The first value under `keys` that `convert` accepts.
    fn first<T>(&self, keys: &[&str], mut convert: impl FnMut(&'a Value) -> Option<T>) -> Option<T> {
        keys.iter().find_map(|key| match key.strip_prefix("*:") {
            Some(tag) => self
                .0
                .iter()
                .filter(|(name, _)| name.rsplit_once(':').is_some_and(|(_, name)| name == tag))
                .find_map(|(_, value)| convert(value)),
            None => self.0.get(*key).and_then(&mut convert),
        })
    }

    /// The first non-empty value as text; numbers are written out as exiftool printed them.
    pub fn string(&self, keys: &[&str]) -> Option<String> {
        self.first(keys, |value| match value {
            Value::String(text) => Some(text.trim()).filter(|text| !text.is_empty()).map(str::to_owned),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
    }

    /// The first non-empty value that is text, not a number.
    fn text(&self, keys: &[&str]) -> Option<String> {
        self.first(keys, |value| value.as_str().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned))
    }

    pub fn number(&self, keys: &[&str]) -> Option<f64> {
        self.first(keys, |value| match value {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse().ok(),
            _ => None,
        })
    }

    pub fn integer<T: TryFrom<u64>>(&self, keys: &[&str]) -> Option<T> {
        self.first(keys, |value| {
            let number = match value {
                Value::Number(number) => number.as_u64(),
                Value::String(text) => text.trim().parse().ok(),
                _ => None,
            };
            number?.try_into().ok()
        })
    }

    /// Whether an XMP boolean is set, which exiftool prints as one or as text.
    pub fn is_true(&self, key: &str) -> bool {
        self.0.get(key).is_some_and(|value| {
            value.as_bool().unwrap_or_else(|| value.as_str().is_some_and(|text| text.eq_ignore_ascii_case("true")))
        })
    }

    /// The values of a list tag in any group, which exiftool prints without the list when there is only one.
    pub fn list(&self, tag: &str) -> &'a [Value] {
        self.values(&format!("*:{tag}"))
    }

    /// The values under `key`, which like those of a list are printed without one when there is only one.
    pub fn values(&self, key: &str) -> &'a [Value] {
        self.first(&[key], |value| Some(value.as_array().map_or(std::slice::from_ref(value), Vec::as_slice)))
            .unwrap_or_default()
    }

    /// A size printed as `W H` (numeric) or `WxH`.
    fn size(&self, keys: &[&str]) -> Option<(u32, u32)> {
        self.first(keys, size)
    }

    /// The part of the sensor data `stored` in a RAW that is the photo; the rest is a margin that no picture of it shows.
    /// The largest, as a file may hold smaller pictures with one of their own. Some programs write zeros.
    fn cropped(&self, stored: (u32, u32)) -> Option<(u32, u32)> {
        self.with_tags(&["DefaultCropSize"])
            .filter_map(|(_, value)| size(value))
            .filter(|(width, height)| (1..=stored.0).contains(width) && (1..=stored.1).contains(height))
            .max_by_key(|(width, height)| u64::from(*width) * u64::from(*height))
    }

    /// The group of the video track, such as `Track1`, in a `QuickTime` file.
    fn video_track(&self) -> Option<&'a str> {
        self.0.iter().find_map(|(key, value)| {
            let (group, tag) = key.split_once(':')?;
            (group.starts_with("Track") && tag == "HandlerType" && value.as_str() == Some("vide")).then_some(group)
        })
    }

    /// Keys whose tag is one of `tags`, with their values.
    pub fn with_tags(&self, tags: &'a [&'a str]) -> impl Iterator<Item = (&'a str, &'a Value)> {
        self.0.iter().filter_map(move |(key, value)| {
            let (_, tag) = key.rsplit_once(':')?;
            tags.contains(&tag).then_some((key.as_str(), value))
        })
    }
}

/// See [`Tags::size`].
fn size(value: &Value) -> Option<(u32, u32)> {
    let (width, height) = value.as_str()?.trim().split_once([' ', 'x'])?;
    Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::Offset;
    use serde_json::json;

    use super::*;
    use crate::capture_time::CaptureTimeSource;

    fn parsed(value: &Value) -> Parsed {
        parse(value.as_object().expect("the sample is an object")).expect("the sample parses")
    }

    /// A Live Photo's still, as exiftool reports an iPhone HEIC (abridged).
    fn live_photo_still() -> Value {
        json!({
            "ExifTool:ExifToolVersion": 13.25,
            "File:FileType": "HEIC",
            "File:MIMEType": "image/heic",
            "IFD0:Make": "Apple",
            "IFD0:Model": "iPhone 15 Pro",
            "IFD0:Orientation": 6,
            "ExifIFD:DateTimeOriginal": "2024:07:14 19:42:07",
            "ExifIFD:OffsetTimeOriginal": "+02:00",
            "ExifIFD:SubSecTimeOriginal": "512",
            "ExifIFD:LensModel": "iPhone 15 Pro back triple camera 6.765mm f/1.78",
            "ExifIFD:ISO": 64,
            "ExifIFD:FNumber": 1.78,
            "ExifIFD:ExposureTime": 0.008_333,
            "ExifIFD:FocalLength": 6.765,
            "ExifIFD:FocalLengthIn35mmFormat": 24,
            "Apple:ContentIdentifier": "0A1B2C3D-4E5F-4071-8293-A4B5C6D7E8F9",
            "Apple:BurstUUID": null,
            "GPS:GPSLatitudeRef": "N",
            "GPS:GPSLatitude": 47.5596,
            "GPS:GPSLongitudeRef": "E",
            "GPS:GPSLongitude": 7.5886,
            "GPS:GPSAltitudeRef": 0,
            "GPS:GPSAltitude": 260.5,
            "QuickTime:Rotation": 90,
            "Composite:ImageSize": "4032 3024",
            "Composite:GPSLatitude": 47.5596,
            "Composite:GPSLongitude": 7.5886,
            "Composite:GPSAltitude": 260.5
        })
    }

    /// The Live Photo's video, as exiftool reports an iPhone MOV (abridged).
    fn live_photo_video() -> Value {
        json!({
            "File:FileType": "MOV",
            "File:MIMEType": "video/quicktime",
            "QuickTime:CreateDate": "2024:07:14 17:42:06",
            "QuickTime:Duration": 2.66,
            "Track1:HandlerType": "soun",
            "Track2:HandlerType": "vide",
            "Track2:ImageWidth": 1920,
            "Track2:ImageHeight": 1440,
            "Track2:CompressorID": "hvc1",
            "Track2:VideoFrameRate": 29.97,
            "Track2:Rotation": 90,
            "Keys:Make": "Apple",
            "Keys:Model": "iPhone 15 Pro",
            "Keys:CreationDate": "2024:07:14 19:42:06+02:00",
            "Keys:ContentIdentifier": "0A1B2C3D-4E5F-4071-8293-A4B5C6D7E8F9",
            "Keys:GPSCoordinates": "47.5596 7.5886 260.5",
            "Composite:ImageSize": "1920 1440",
            "Composite:Rotation": 90,
            "Composite:GPSLatitude": 47.5596,
            "Composite:GPSLongitude": 7.5886
        })
    }

    #[test]
    fn a_live_photo_pair_shares_its_content_identifier() {
        let still = parsed(&live_photo_still());
        let video = parsed(&live_photo_video());
        assert_eq!(still.live_photo_id.as_deref(), Some("0A1B2C3D-4E5F-4071-8293-A4B5C6D7E8F9"));
        assert_eq!(still.live_photo_id, video.live_photo_id);

        assert_eq!((still.kind, still.mime_type.as_str()), (MediaKind::Image, "image/heic"));
        assert_eq!((still.width, still.height, still.orientation), (Some(3024), Some(4032), Orientation::Rotate90));
        assert_eq!(still.make.as_deref(), Some("Apple"));
        assert_eq!(still.lens.as_deref(), Some("iPhone 15 Pro back triple camera 6.765mm f/1.78"));
        assert_eq!(
            still.exposure,
            Exposure { iso: Some(64), f_number: Some(1.78), exposure_time: Some(0.008_333), focal_length: Some(6.765) }
        );
        assert_eq!(still.gps, Some(Gps { latitude: 47.5596, longitude: 7.5886, altitude: Some(260.5) }));
        assert_eq!(still.burst_id, None);
        assert!(!still.camera_raw);
        assert!(still.names_camera());
        assert_eq!(still.video, None);
        assert_eq!(
            still.capture_time,
            Some(CaptureTime {
                local: date(2024, 7, 14).at(19, 42, 7, 512_000_000),
                offset: Some(Offset::from_seconds(7200).expect("in range")),
                source: CaptureTimeSource::Offset,
            })
        );

        assert_eq!((video.kind, video.width, video.height), (MediaKind::Video, Some(1440), Some(1920)));
        assert_eq!(video.capture_time.map(|time| time.local), Some(date(2024, 7, 14).at(19, 42, 6, 0)));
        assert_eq!(
            video.video,
            Some(VideoFields {
                duration: Some(Duration::from_millis(2660)),
                codec: Some("hvc1".into()),
                frame_rate: Some(29.97)
            })
        );
        assert_eq!(video.model.as_deref(), Some("iPhone 15 Pro"));
        assert_eq!(video.exposure, Exposure::default());
    }

    #[test]
    fn bursts_are_identified_by_apple_and_google_ids() {
        let mut apple = live_photo_still();
        apple["Apple:BurstUUID"] = json!("6F2A41E0-8D3B-4C9E-9F1A-2B3C4D5E6F70");
        assert_eq!(parsed(&apple).burst_id.as_deref(), Some("6F2A41E0-8D3B-4C9E-9F1A-2B3C4D5E6F70"));
        let pixel = json!({
            "File:FileType": "JPEG",
            "File:MIMEType": "image/jpeg",
            "IFD0:Make": "Google",
            "IFD0:Model": "Pixel 8",
            "XMP-GCamera:BurstID": "d8b5c1c4-2e0f-4a8b-9b7e-0c3c2a1f5e6d",
            "XMP-GCamera:BurstPrimary": 1
        });
        assert_eq!(parsed(&pixel).burst_id.as_deref(), Some("d8b5c1c4-2e0f-4a8b-9b7e-0c3c2a1f5e6d"));
    }

    #[test]
    fn a_camera_raw_has_what_pairing_needs() {
        let raw = parsed(&json!({
            "File:FileType": "CR2",
            "File:MIMEType": "image/x-canon-cr2",
            "IFD0:Make": "Canon",
            "IFD0:Model": "Canon EOS 5D Mark IV",
            "IFD0:Orientation": 8,
            "ExifIFD:DateTimeOriginal": "2021:08:01 10:15:30",
            "ExifIFD:SubSecTimeOriginal": "07",
            "ExifIFD:SerialNumber": "012345678901",
            "ExifIFD:LensModel": "EF24-70mm f/2.8L II USM",
            "Canon:FileNumber": 1_234_567,
            "Canon:SerialNumber": 999,
            "Composite:ImageSize": "6720 4480",
            "Composite:LensID": 747
        }));
        assert!(raw.camera_raw);
        assert_eq!(raw.serial_number.as_deref(), Some("012345678901"));
        assert_eq!(raw.image_number.as_deref(), Some("1234567"));
        assert_eq!((raw.width, raw.height), (Some(4480), Some(6720)));
        assert_eq!(raw.lens.as_deref(), Some("EF24-70mm f/2.8L II USM"));
        assert_eq!(raw.capture_time.map(|time| time.local), Some(date(2021, 8, 1).at(10, 15, 30, 70_000_000)));
        assert_eq!(raw.capture_time.map(|time| time.source), Some(CaptureTimeSource::Local));
    }

    #[test]
    fn a_camera_raw_is_as_large_as_its_photo_not_as_its_sensor() {
        let size = |file_type: &str, orientation: u8, crops: &[(&str, Value)]| {
            let mut file = json!({
                "File:FileType": file_type,
                "File:MIMEType": "image/x-sony-arw",
                "IFD0:Orientation": orientation,
                "Composite:ImageSize": "7168 5120",
            });
            for (group, crop) in crops {
                file[format!("{group}:DefaultCropSize")] = crop.clone();
            }
            let parsed = parsed(&file);
            (parsed.width.expect("a width"), parsed.height.expect("a height"))
        };
        let photo = ("SubIFD", json!("7008 4672"));
        assert_eq!(size("ARW", 1, std::slice::from_ref(&photo)), (7008, 4672));
        assert_eq!(size("ARW", 8, std::slice::from_ref(&photo)), (4672, 7008));
        assert_eq!(
            size("DNG", 1, &[("IFD0", json!("0 0")), photo.clone(), ("SubIFD2", json!("256 171"))]),
            (7008, 4672)
        );
        assert_eq!(size("DNG", 1, &[("SubIFD", json!("7168 5120"))]), (7168, 5120));
        for none in ["0 0", "7008 0", "7169 4672", "7008 5121", "4672 7008 1", "7008.5 4672", "-7008 4672", "undef", ""]
        {
            assert_eq!(size("ARW", 1, &[("SubIFD", json!(none))]), (7168, 5120), "{none:?}");
        }
        assert_eq!(size("ARW", 1, &[("SubIFD", json!(7008))]), (7168, 5120));
        assert_eq!(size("ARW", 1, &[]), (7168, 5120));
        assert_eq!(size("TIFF", 1, &[photo]), (7168, 5120), "what is no RAW is shown whole");
    }

    #[test]
    fn a_screenshot_names_no_camera() {
        let screenshot = parsed(&json!({
            "File:FileType": "PNG",
            "File:MIMEType": "image/png",
            "PNG:ImageWidth": 1179,
            "PNG:ImageHeight": 2556,
            "XMP-exif:UserComment": "Screenshot",
            "XMP-exif:DateTimeOriginal": "2024:03:02 08:09:10",
            "Composite:ImageSize": "1179 2556"
        }));
        assert!(!screenshot.names_camera());
        assert_eq!(
            (screenshot.width, screenshot.height, screenshot.orientation),
            (Some(1179), Some(2556), Orientation::Normal)
        );
        assert_eq!(screenshot.capture_time.map(|time| time.source), Some(CaptureTimeSource::Local));
        assert_eq!((screenshot.gps, screenshot.serial_number, screenshot.live_photo_id), (None, None, None));
    }

    #[test]
    fn missing_and_odd_values_do_not_fail_the_parse() {
        let odd = parsed(&json!({
            "File:MIMEType": "image/jpeg",
            "File:ImageWidth": 640,
            "File:ImageHeight": "480",
            "IFD0:Make": "   ",
            "IFD0:Model": 5,
            "IFD0:Orientation": 9,
            "ExifIFD:DateTimeOriginal": "0000:00:00 00:00:00",
            "Composite:GPSLatitude": 0,
            "Composite:GPSLongitude": 0,
            "ExifIFD:LensModel": ["not", "text"],
            "ExifIFD:ISO": 0,
            "ExifIFD:FNumber": -2.8,
            "ExifIFD:ExposureTime": "fast",
            "Composite:ShutterSpeed": "0.004",
            "ExifIFD:FocalLength": null
        }));
        assert_eq!((odd.width, odd.height, odd.orientation), (Some(640), Some(480), Orientation::Normal));
        assert!(odd.names_camera());
        assert_eq!((odd.make, odd.model.as_deref()), (None, Some("5")));
        assert_eq!((odd.capture_time, odd.gps, odd.lens), (None, None, None));
        assert_eq!(
            odd.exposure,
            Exposure { iso: None, f_number: None, exposure_time: Some(0.004), focal_length: None },
            "a nonsensical value counts as missing, and the next tag stands in"
        );
    }

    #[test]
    fn gps_falls_back_to_the_exif_references_and_rejects_nonsense() {
        let gps = |value: Value| super::gps(&Tags::new(value.as_object().expect("an object")));
        assert_eq!(
            gps(json!({"GPS:GPSLatitude": 33.86, "GPS:GPSLatitudeRef": "S", "GPS:GPSLongitude": 151.2,
                       "GPS:GPSLongitudeRef": "E", "GPS:GPSAltitude": 3.0, "GPS:GPSAltitudeRef": 1})),
            Some(Gps { latitude: -33.86, longitude: 151.2, altitude: Some(-3.0) })
        );
        assert_eq!(gps(json!({"Composite:GPSLatitude": 91.0, "Composite:GPSLongitude": 10.0})), None);
        assert_eq!(gps(json!({"Composite:GPSLatitude": 10.0, "Composite:GPSLongitude": -180.5})), None);
        assert_eq!(gps(json!({"Composite:GPSLatitude": 10.0})), None);
        assert_eq!(
            gps(json!({"Composite:GPSLatitude": "10.5", "Composite:GPSLongitude": "-3"})).map(|gps| gps.longitude),
            Some(-3.0)
        );
    }

    #[test]
    fn files_that_are_not_media_are_unsupported() {
        for mime_type in [json!("text/plain"), json!("application/pdf"), json!("audio/mpeg"), json!(null)] {
            let result = parse(json!({"File:MIMEType": mime_type}).as_object().expect("an object"));
            assert!(matches!(result, Err(Error::Unsupported { .. })), "{mime_type}");
        }
    }

    #[test]
    fn orientations_convert_both_ways() {
        for value in 1..=8 {
            let orientation = Orientation::from_exif(value).expect("valid");
            assert_eq!(u64::from(orientation.exif()), value);
            assert_eq!(orientation.swaps_dimensions(), value >= 5);
        }
        assert_eq!(Orientation::from_exif(0), None);
        assert_eq!(Orientation::from_rotation(-90), Some(Orientation::Rotate270));
        assert_eq!(Orientation::from_rotation(450), Some(Orientation::Rotate90));
        assert_eq!(Orientation::from_rotation(45), None);
    }
}
