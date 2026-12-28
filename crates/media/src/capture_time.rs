//! When a photo or video was taken, from the date tags exiftool reports.

use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, Offset, TimeZone};
use tzf_rs::EmbeddedFinder;

use crate::metadata::{Gps, Tags};

/// Local wall-clock time of the capture and, where known, its UTC offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureTime {
    /// The time as the camera's clock showed it, with subseconds where the file has them.
    pub local: DateTime,
    pub offset: Option<Offset>,
    pub source: CaptureTimeSource,
}

/// Where the offset of a [`CaptureTime`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureTimeSource {
    /// The file states it, or states the time in UTC.
    Offset,
    /// The time zone at the file's GPS position.
    Gps,
    /// Unknown: the time is local only.
    Local,
}

/// A date tag, the tags that complete it, and whether it is UTC by definition.
struct Candidate {
    key: &'static str,
    offset: Option<&'static str>,
    subseconds: Option<&'static str>,
    utc: bool,
}

const fn candidate(key: &'static str) -> Candidate {
    Candidate { key, offset: None, subseconds: None, utc: false }
}

/// In order of preference. Apple's `com.apple.quicktime.creationdate` carries an offset;
/// `QuickTime`'s own `CreateDate` is UTC by specification.
const CANDIDATES: &[Candidate] = &[
    candidate("Keys:CreationDate"),
    Candidate {
        key: "ExifIFD:DateTimeOriginal",
        offset: Some("ExifIFD:OffsetTimeOriginal"),
        subseconds: Some("ExifIFD:SubSecTimeOriginal"),
        utc: false,
    },
    candidate("XMP-exif:DateTimeOriginal"),
    candidate("XMP-photoshop:DateCreated"),
    Candidate {
        key: "ExifIFD:CreateDate",
        offset: Some("ExifIFD:OffsetTimeDigitized"),
        subseconds: Some("ExifIFD:SubSecTimeDigitized"),
        utc: false,
    },
    candidate("XMP-xmp:CreateDate"),
    Candidate { key: "QuickTime:CreateDate", offset: None, subseconds: None, utc: true },
];

static TIME_ZONES: LazyLock<EmbeddedFinder> = LazyLock::new(EmbeddedFinder::new);

pub(crate) fn capture_time(tags: &Tags, gps: Option<&Gps>) -> Option<CaptureTime> {
    CANDIDATES.iter().find_map(|candidate| {
        let mut stamp = parse_datetime(&tags.string(&[candidate.key])?)?;
        if !stamp.has_subseconds
            && let Some(nanos) =
                candidate.subseconds.and_then(|key| tags.string(&[key])).and_then(|s| parse_subseconds(&s))
        {
            stamp.local = stamp.local.with().subsec_nanosecond(i32::try_from(nanos).ok()?).build().ok()?;
        }
        if stamp.offset.is_none() {
            stamp.offset = candidate.offset.and_then(|key| tags.string(&[key])).and_then(|s| parse_offset(&s));
        }
        resolve(stamp, candidate.utc, gps)
    })
}

fn resolve(stamp: Stamp, utc: bool, gps: Option<&Gps>) -> Option<CaptureTime> {
    let zone = gps.and_then(time_zone_at);
    if let Some(offset) = stamp.offset {
        return Some(CaptureTime { local: stamp.local, offset: Some(offset), source: CaptureTimeSource::Offset });
    }
    if utc {
        let timestamp = TimeZone::UTC.to_timestamp(stamp.local).ok()?;
        return Some(match zone {
            Some(zone) => at_offset(timestamp, zone.to_offset(timestamp)),
            None => CaptureTime { local: stamp.local, offset: Some(Offset::UTC), source: CaptureTimeSource::Offset },
        });
    }
    Some(match zone {
        Some(zone) => {
            // A local time in a DST gap or fold keeps its wall-clock reading; the offset in force
            // before the transition is taken, as a camera clock is usually set by hand and late.
            let offset = match zone.to_ambiguous_timestamp(stamp.local).offset() {
                AmbiguousOffset::Unambiguous { offset } => offset,
                AmbiguousOffset::Gap { before, .. } | AmbiguousOffset::Fold { before, .. } => before,
            };
            CaptureTime { local: stamp.local, offset: Some(offset), source: CaptureTimeSource::Gps }
        }
        None => CaptureTime { local: stamp.local, offset: None, source: CaptureTimeSource::Local },
    })
}

/// What the clocks at `gps` showed at `moment`; `None` where no time zone is known.
#[must_use]
pub fn local_time_at(moment: Timestamp, gps: &Gps) -> Option<CaptureTime> {
    Some(at_offset(moment, time_zone_at(gps)?.to_offset(moment)))
}

fn at_offset(moment: Timestamp, offset: Offset) -> CaptureTime {
    CaptureTime { local: offset.to_datetime(moment), offset: Some(offset), source: CaptureTimeSource::Gps }
}

fn time_zone_at(gps: &Gps) -> Option<TimeZone> {
    let name = TIME_ZONES.get_tz_name(gps.longitude, gps.latitude);
    if name.is_empty() { None } else { jiff::tz::db().get(name).ok() }
}

/// The seconds since 1970 of a time that is no capture time. One without an offset is taken for UTC.
pub(crate) fn moment(text: &str) -> Option<i64> {
    let stamp = parse_datetime(text)?;
    Some(stamp.offset.unwrap_or(Offset::UTC).to_timestamp(stamp.local).ok()?.as_second())
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Stamp {
    local: DateTime,
    offset: Option<Offset>,
    has_subseconds: bool,
}

/// Parses `YYYY:MM:DD HH:MM[:SS][.fraction][Z|±HH[:MM]]` as exiftool prints EXIF and `QuickTime`
/// dates, and the ISO 8601 form XMP uses. A date without a time is rejected, as are the zeroed
/// dates cameras write when their clock was never set.
fn parse_datetime(text: &str) -> Option<Stamp> {
    let mut cursor = Cursor(text.trim().trim_end_matches('\0').as_bytes());
    let year = cursor.number(4)?;
    cursor.separator(b":-")?;
    let month = cursor.number(2)?;
    cursor.separator(b":-")?;
    let day = cursor.number(2)?;
    cursor.separator(b" T")?;
    let hour = cursor.number(2)?;
    cursor.separator(b":")?;
    let minute = cursor.number(2)?;
    let second = if cursor.separator(b":").is_some() { cursor.number(2)? } else { 0 };
    let (nanos, has_subseconds) = if cursor.separator(b".").is_some() {
        let digits = cursor.digits();
        (parse_subseconds(digits)?, true)
    } else {
        (0, false)
    };
    let offset = match cursor.0 {
        [] => None,
        rest => Some(parse_offset(std::str::from_utf8(rest).ok()?)?),
    };
    if year == 0 {
        return None;
    }
    let local = DateTime::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
        i8::try_from(hour).ok()?,
        i8::try_from(minute).ok()?,
        i8::try_from(second).ok()?,
        i32::try_from(nanos).ok()?,
    )
    .ok()?;
    Some(Stamp { local, offset, has_subseconds })
}

/// Parses `Z`, `±HH`, `±HHMM` or `±HH:MM`.
fn parse_offset(text: &str) -> Option<Offset> {
    let text = text.trim();
    if text == "Z" {
        return Some(Offset::UTC);
    }
    let mut cursor = Cursor(text.as_bytes());
    let sign = match cursor.separator(b"+-")? {
        b'-' => -1,
        _ => 1,
    };
    let hours = cursor.number(2)?;
    cursor.separator(b":");
    let minutes = if cursor.0.is_empty() { 0 } else { cursor.number(2)? };
    if !cursor.0.is_empty() || minutes >= 60 {
        return None;
    }
    Offset::from_seconds(sign * i32::try_from(hours * 3600 + minutes * 60).ok()?).ok()
}

/// The fraction of a second written as digits (`"05"` is 50 ms), in nanoseconds. Digits past
/// nanoseconds are dropped; trailing junk after the digits is ignored.
fn parse_subseconds(text: &str) -> Option<u32> {
    let digits: String = text.trim().chars().take_while(char::is_ascii_digit).take(9).collect();
    if digits.is_empty() {
        return None;
    }
    format!("{digits:0<9}").parse().ok()
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn number(&mut self, length: usize) -> Option<u32> {
        let digits = self.0.get(..length)?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.0 = &self.0[length..];
        std::str::from_utf8(digits).ok()?.parse().ok()
    }

    fn digits(&mut self) -> &'a str {
        let length = self.0.iter().take_while(|byte| byte.is_ascii_digit()).count();
        let (digits, rest) = self.0.split_at(length);
        self.0 = rest;
        std::str::from_utf8(digits).unwrap_or_default()
    }

    fn separator(&mut self, allowed: &[u8]) -> Option<u8> {
        let (&first, rest) = self.0.split_first()?;
        allowed.contains(&first).then(|| {
            self.0 = rest;
            first
        })
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use serde_json::json;

    use super::*;

    fn offset(hours: i32, minutes: i32) -> Offset {
        Offset::from_seconds(hours * 3600 + minutes * 60).expect("the offset is in range")
    }

    #[test]
    fn a_moment_shows_the_local_time_of_its_position() {
        let moment = |text: &str| text.parse::<Timestamp>().expect("a timestamp");
        let at = |latitude, longitude| Gps { latitude, longitude, altitude: None };

        let berlin = at(52.52, 13.405);
        let summer = local_time_at(moment("2019-07-01T22:30:00Z"), &berlin).expect("a time zone");
        assert_eq!((summer.local, summer.offset), (date(2019, 7, 2).at(0, 30, 0, 0), Some(offset(2, 0))));
        assert_eq!(summer.source, CaptureTimeSource::Gps);
        let winter = local_time_at(moment("2019-01-01T22:30:00Z"), &berlin).expect("a time zone");
        assert_eq!((winter.local, winter.offset), (date(2019, 1, 1).at(23, 30, 0, 0), Some(offset(1, 0))));
        let kathmandu = local_time_at(moment("2019-01-01T00:00:00Z"), &at(27.7172, 85.324)).expect("a time zone");
        assert_eq!(kathmandu.offset, Some(offset(5, 45)));
    }

    #[test]
    fn dates_parse_in_the_forms_exiftool_prints() {
        let cases = [
            ("2024:05:01 12:34:56", Some((date(2024, 5, 1).at(12, 34, 56, 0), None, false))),
            ("2024:05:01 12:34:56.05", Some((date(2024, 5, 1).at(12, 34, 56, 50_000_000), None, true))),
            ("2024:05:01 12:34:56+05:45", Some((date(2024, 5, 1).at(12, 34, 56, 0), Some(offset(5, 45)), false))),
            (
                "2024:05:01 12:34:56.123-03:30",
                Some((date(2024, 5, 1).at(12, 34, 56, 123_000_000), Some(offset(-3, -30)), true)),
            ),
            ("2024:05:01 12:34:56Z", Some((date(2024, 5, 1).at(12, 34, 56, 0), Some(Offset::UTC), false))),
            ("2024-05-01T12:34:56+0200", Some((date(2024, 5, 1).at(12, 34, 56, 0), Some(offset(2, 0)), false))),
            ("2024-05-01T12:34+02", Some((date(2024, 5, 1).at(12, 34, 0, 0), Some(offset(2, 0)), false))),
            ("  2024:05:01 12:34:56\0", Some((date(2024, 5, 1).at(12, 34, 56, 0), None, false))),
            ("2024:05:01 12:34:56.1234567891", Some((date(2024, 5, 1).at(12, 34, 56, 123_456_789), None, true))),
            ("0000:00:00 00:00:00", None),
            ("0000:01:01 00:00:00", None),
            ("    :  :     :  :  ", None),
            ("2024:05:01", None),
            ("2024:02:30 10:00:00", None),
            ("2024:05:01 24:00:00", None),
            ("2024:05:01 12:34:56 junk", None),
            ("2024:05:01 12:34:56+05:75", None),
            ("", None),
        ];
        for (text, expected) in cases {
            let parsed = parse_datetime(text).map(|stamp| (stamp.local, stamp.offset, stamp.has_subseconds));
            assert_eq!(parsed, expected, "{text:?}");
        }
    }

    #[test]
    fn offsets_and_subseconds_parse_strictly() {
        assert_eq!(parse_offset("+05:45"), Some(offset(5, 45)));
        assert_eq!(parse_offset("-0930"), Some(offset(-9, -30)));
        assert_eq!(parse_offset("+14:00"), Some(offset(14, 0)));
        for bad in ["", "   :  ", "05:00", "+5:00", "+05:0", "+05:00:00", "+99:00"] {
            assert_eq!(parse_offset(bad), None, "{bad:?}");
        }
        assert_eq!(parse_subseconds("050"), Some(50_000_000));
        assert_eq!(parse_subseconds("5"), Some(500_000_000));
        assert_eq!(parse_subseconds("123 "), Some(123_000_000));
        assert_eq!(parse_subseconds("1234567891"), Some(123_456_789));
        assert_eq!(parse_subseconds(""), None);
        assert_eq!(parse_subseconds("  "), None);
    }

    fn resolved(raw: &serde_json::Value) -> Option<CaptureTime> {
        let tags = Tags::new(raw.as_object().expect("the sample is an object"));
        capture_time(&tags, crate::metadata::gps(&tags).as_ref())
    }

    #[test]
    fn exif_offset_and_subseconds_complete_the_original_date() {
        let time = resolved(&json!({
            "ExifIFD:DateTimeOriginal": "2024:03:31 02:30:00",
            "ExifIFD:SubSecTimeOriginal": "050",
            "ExifIFD:OffsetTimeOriginal": "+05:45",
            "Composite:GPSLatitude": 52.52,
            "Composite:GPSLongitude": 13.40,
        }));
        assert_eq!(
            time,
            Some(CaptureTime {
                local: date(2024, 3, 31).at(2, 30, 0, 50_000_000),
                offset: Some(offset(5, 45)),
                source: CaptureTimeSource::Offset,
            })
        );
    }

    #[test]
    fn numeric_subseconds_from_exiftool_json_are_read() {
        let time =
            resolved(&json!({"ExifIFD:DateTimeOriginal": "2024:05:01 10:00:00", "ExifIFD:SubSecTimeOriginal": 123}));
        assert_eq!(time.map(|time| time.local), Some(date(2024, 5, 1).at(10, 0, 0, 123_000_000)));
    }

    #[test]
    fn gps_supplies_the_offset_across_dst_edges() {
        let berlin = |local: &str| {
            resolved(&json!({
                "ExifIFD:DateTimeOriginal": local,
                "Composite:GPSLatitude": 52.52,
                "Composite:GPSLongitude": 13.40,
            }))
            .map(|time| (time.offset, time.source))
        };
        let gps = |hours| Some((Some(offset(hours, 0)), CaptureTimeSource::Gps));
        assert_eq!(berlin("2024:01:15 12:00:00"), gps(1));
        assert_eq!(berlin("2024:07:15 12:00:00"), gps(2));
        // 02:30 does not exist on the spring-forward day and occurs twice on the fall-back day.
        assert_eq!(berlin("2024:03:31 02:30:00"), gps(1));
        assert_eq!(berlin("2024:10:27 02:30:00"), gps(2));
        assert_eq!(berlin("2024:10:27 03:30:00"), gps(1));
    }

    #[test]
    fn gps_finds_offsets_off_the_hour() {
        let time = resolved(&json!({
            "ExifIFD:DateTimeOriginal": "2024:05:01 10:00:00",
            "Composite:GPSLatitude": 27.7172,
            "Composite:GPSLongitude": 85.3240,
        }));
        assert_eq!(time.map(|time| time.offset), Some(Some(offset(5, 45))));
    }

    #[test]
    fn without_offset_or_position_the_time_stays_local() {
        let time = resolved(&json!({"ExifIFD:DateTimeOriginal": "2024:05:01 10:00:00"}));
        assert_eq!(
            time,
            Some(CaptureTime {
                local: date(2024, 5, 1).at(10, 0, 0, 0),
                offset: None,
                source: CaptureTimeSource::Local
            })
        );
    }

    #[test]
    fn quicktime_create_date_is_utc() {
        let utc = json!({"QuickTime:CreateDate": "2024:07:01 10:00:00"});
        assert_eq!(
            resolved(&utc),
            Some(CaptureTime {
                local: date(2024, 7, 1).at(10, 0, 0, 0),
                offset: Some(Offset::UTC),
                source: CaptureTimeSource::Offset,
            })
        );
        let with_position = json!({
            "QuickTime:CreateDate": "2024:07:01 10:00:00",
            "Composite:GPSLatitude": 37.3318,
            "Composite:GPSLongitude": -122.0312,
        });
        assert_eq!(
            resolved(&with_position),
            Some(CaptureTime {
                local: date(2024, 7, 1).at(3, 0, 0, 0),
                offset: Some(offset(-7, 0)),
                source: CaptureTimeSource::Gps,
            })
        );
    }

    #[test]
    fn apple_creation_date_wins_over_the_utc_date() {
        let time = resolved(&json!({
            "QuickTime:CreateDate": "2023:06:01 16:30:12",
            "Keys:CreationDate": "2023:06:01 18:30:12+02:00",
        }));
        assert_eq!(
            time,
            Some(CaptureTime {
                local: date(2023, 6, 1).at(18, 30, 12, 0),
                offset: Some(offset(2, 0)),
                source: CaptureTimeSource::Offset,
            })
        );
    }

    #[test]
    fn unusable_dates_fall_through_to_the_next_tag() {
        let time = resolved(&json!({
            "ExifIFD:DateTimeOriginal": "0000:00:00 00:00:00",
            "ExifIFD:CreateDate": "2020:02:02 20:20:20",
            "ExifIFD:OffsetTimeDigitized": "-05:00",
        }));
        assert_eq!(
            time.map(|time| (time.local, time.offset)),
            Some((date(2020, 2, 2).at(20, 20, 20, 0), Some(offset(-5, 0))))
        );
        assert_eq!(resolved(&json!({"QuickTime:CreateDate": "0000:00:00 00:00:00"})), None);
        assert_eq!(resolved(&json!({})), None);
    }
}
