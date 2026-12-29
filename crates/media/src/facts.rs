//! What is known of a picture, written into a file Elea made itself.

use std::path::Path;

use elea_protocol::{Camera, Coordinates};
use jiff::civil::DateTime;
use serde_json::{Map, Value};

use crate::Media;
use crate::error::Error;
use crate::files::regular_file;
use crate::metadata::Tags;

/// What a file says of whose picture it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Credit {
    pub artist: Option<String>,
    pub copyright: Option<String>,
}

impl Credit {
    /// What the EXIF of a file says, from exiftool's JSON object for it.
    #[must_use]
    pub fn of(raw: &Map<String, Value>) -> Self {
        let tags = Tags::new(raw);
        Self { artist: tags.string(&["IFD0:Artist"]), copyright: tags.string(&["IFD0:Copyright"]) }
    }
}

/// When, where, with what and by whom a picture was taken.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Facts<'a> {
    /// The wall-clock time where it was taken, and the UTC offset in seconds when known.
    pub taken: Option<(DateTime, Option<i32>)>,
    pub position: Option<Coordinates>,
    pub camera: Option<&'a Camera>,
    pub credit: Option<&'a Credit>,
}

impl Media {
    /// Writes `facts` as EXIF into a JPEG that has none. On an error the picture is as it was.
    pub async fn write_facts(&self, path: &Path, facts: &Facts<'_>) -> Result<(), Error> {
        let tags = tags(facts);
        if tags.is_empty() {
            return Ok(());
        }
        self.exiftool.write_in_room(&regular_file(path).await?, &tags).await
    }
}

/// The assignments for exiftool, with numeric values.
fn tags(Facts { taken, position, camera, credit }: &Facts<'_>) -> Vec<String> {
    let (mut tags, mut texts) = (Vec::new(), Vec::new());
    // EXIF has four digits for the year.
    if let Some((local, offset)) = taken.filter(|(local, _)| (1..=9999).contains(&local.year())) {
        tags.push(format!("-ExifIFD:DateTimeOriginal={}", local.strftime("%Y:%m:%d %H:%M:%S")));
        if local.subsec_nanosecond() > 0 {
            let digits = format!("{:09}", local.subsec_nanosecond());
            tags.push(format!("-ExifIFD:SubSecTimeOriginal={}", digits.trim_end_matches('0')));
        }
        if let Some(offset) = offset {
            let sign = if offset < 0 { '-' } else { '+' };
            let minutes = offset.unsigned_abs() / 60;
            tags.push(format!("-ExifIFD:OffsetTimeOriginal={sign}{:02}:{:02}", minutes / 60, minutes % 60));
        }
    }
    if let Some(Coordinates { latitude, longitude, altitude }) = position {
        tags.push(format!("-GPS:GPSLatitude={}", latitude.abs()));
        tags.push(format!("-GPS:GPSLatitudeRef={}", if *latitude < 0.0 { 'S' } else { 'N' }));
        tags.push(format!("-GPS:GPSLongitude={}", longitude.abs()));
        tags.push(format!("-GPS:GPSLongitudeRef={}", if *longitude < 0.0 { 'W' } else { 'E' }));
        if let Some(altitude) = altitude {
            tags.push(format!("-GPS:GPSAltitude={}", altitude.abs()));
            tags.push(format!("-GPS:GPSAltitudeRef={}", u8::from(*altitude < 0.0)));
        }
    }
    if let Some(Camera { make, model, lens }) = camera {
        texts.extend([("IFD0:Make", make), ("IFD0:Model", model), ("ExifIFD:LensModel", lens)]);
    }
    if let Some(Credit { artist, copyright }) = credit {
        texts.extend([("IFD0:Artist", artist), ("IFD0:Copyright", copyright)]);
    }
    for (tag, value) in texts {
        // Each argument is a line, and the values come from files of strangers.
        let value = value.as_deref().unwrap_or_default().replace(char::is_control, " ");
        if !value.trim().is_empty() {
            tags.push(format!("-{tag}={}", value.trim()));
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Camera, Coordinates};
    use jiff::civil::date;

    use super::{Facts, tags};

    #[test]
    fn nothing_known_is_nothing_written() {
        let nameless = Camera { make: None, model: Some(" \n".into()), lens: None };

        let ancient = Some((date(-44, 3, 15).at(12, 0, 0, 0), None));
        for facts in [
            Facts::default(),
            Facts { camera: Some(&nameless), ..Facts::default() },
            Facts { taken: ancient, ..Facts::default() },
        ] {
            assert_eq!(tags(&facts), Vec::<String>::new());
        }
    }

    #[test]
    fn times_keep_their_fraction_and_offset() {
        for (nanoseconds, offset, expected) in [
            (0, None, &["-ExifIFD:DateTimeOriginal=0987:06:05 04:03:02"][..]),
            (
                50_000_000,
                Some(-34_200),
                &[
                    "-ExifIFD:DateTimeOriginal=0987:06:05 04:03:02",
                    "-ExifIFD:SubSecTimeOriginal=05",
                    "-ExifIFD:OffsetTimeOriginal=-09:30",
                ],
            ),
        ] {
            let taken = Some((date(987, 6, 5).at(4, 3, 2, nanoseconds), offset));
            assert_eq!(tags(&Facts { taken, ..Facts::default() }), expected);
        }
    }

    #[test]
    fn positions_say_their_hemisphere_and_which_side_of_the_sea() {
        let position = Some(Coordinates { latitude: -0.000_000_1, longitude: 151.25, altitude: Some(-3.5) });
        assert_eq!(
            tags(&Facts { position, ..Facts::default() }),
            [
                "-GPS:GPSLatitude=0.0000001",
                "-GPS:GPSLatitudeRef=S",
                "-GPS:GPSLongitude=151.25",
                "-GPS:GPSLongitudeRef=E",
                "-GPS:GPSAltitude=3.5",
                "-GPS:GPSAltitudeRef=1",
            ]
        );
    }

    #[test]
    fn a_camera_name_stays_one_argument() {
        let camera = Camera { make: Some("Evil\n-execute\r\n-delete_original!".into()), model: None, lens: None };
        assert_eq!(
            tags(&Facts { camera: Some(&camera), ..Facts::default() }),
            ["-IFD0:Make=Evil -execute  -delete_original!"]
        );
    }
}
