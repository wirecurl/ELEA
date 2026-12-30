//! Copies to pass on, made with the real tools of files that tell a lot.

use std::ffi::OsStr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use elea_media::{
    CaptureTimeSource, Clip, Confine, CopyFormat, Credit, Cut, Error, Facts, Limits, Media, PhotoCopy, PhotoSource,
    RawProcess, Recorded, TextLine, Tools, VideoCodec, VideoFacts, Workplaces,
};
use elea_protocol::Coordinates;
use jiff::civil::date;
use jiff::tz::Offset;
use serde_json::Value;

fn media() -> Media {
    let workplaces = Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() };
    let confine = Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs");
    Media::new(Tools::default(), Limits::for_resources(None, NonZeroUsize::MIN), confine, workplaces)
}

fn tool<S: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = S>) {
    let output = Command::new(program).args(args).output().unwrap_or_else(|error| panic!("{program}: {error}"));
    assert!(output.status.success(), "{program} failed: {}", String::from_utf8_lossy(&output.stderr));
}

/// A picture of one grey; the extension picks the format.
fn grey(dir: &Path, name: &str, (width, height): (u32, u32), options: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let source = format!("color=c=0x646464:size={width}x{height}");
    let args = ["-v", "error", "-f", "lavfi", "-i", &source, "-frames:v", "1", "-update", "1"];
    tool("ffmpeg", args.iter().chain(options).map(OsStr::new).chain([path.as_os_str()]));
    path
}

/// What `vips` says about a part of a picture, whose brightness goes from 0 to 255.
fn measure(dir: &Path, what: &str, picture: &Path, area: [u32; 4]) -> f64 {
    let part = dir.join("part.png");
    let area = area.map(|number| number.to_string());
    let args = [OsStr::new("extract_area"), picture.as_os_str(), part.as_os_str()];
    tool("vips", args.into_iter().chain(area.iter().map(OsStr::new)));
    let output = Command::new("vips").env("LC_ALL", "C").arg(what).arg(&part).output().expect("vips runs");
    String::from_utf8_lossy(&output.stdout).trim().parse().expect("a number")
}

#[tokio::test]
async fn a_copy_is_an_upright_jpeg_no_larger_than_wanted() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let photo = grey(dir.path(), "photo.jpg", (3000, 2000), &[]);
    tool("exiftool", [OsStr::new("-q"), OsStr::new("-Orientation#=6"), photo.as_os_str()]);
    let metadata = media.read(&photo).await.expect("readable");
    let out = dir.path().join("copy.jpg");
    for (edge, size) in [(Some(2048), (1365, 2048)), (Some(4096), (2000, 3000)), (None, (2000, 3000))] {
        let source = PhotoSource::Original { path: &photo, metadata: &metadata, raw: RawProcess::Plain };
        media.copy_photo(source, PhotoCopy { edge, ..PhotoCopy::default() }, &out).await.expect("drawn");
        let copy = media.read(&out).await.expect("readable").parsed;
        assert_eq!((copy.width, copy.height), (Some(size.0), Some(size.1)), "{edge:?}");
        assert_eq!((copy.mime_type.as_str(), copy.orientation.exif()), ("image/jpeg", 1));
    }
}

#[tokio::test]
async fn a_text_stands_in_the_lower_right_corner_of_every_kind_of_photo() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let out = dir.path().join("copy.jpg");
    let short = TextLine::new("-© <Anna> & Bö").expect("a line");
    let wide = TextLine::new(&"W".repeat(80)).expect("a line");
    for photo in [
        grey(dir.path(), "photo.jpg", (800, 600), &[]),
        grey(dir.path(), "deep.png", (800, 600), &["-pix_fmt", "rgb48be"]),
        grey(dir.path(), "clear.png", (800, 600), &["-pix_fmt", "rgba"]),
        grey(dir.path(), "grey.png", (800, 600), &["-pix_fmt", "gray"]),
    ] {
        let metadata = media.read(&photo).await.expect("readable");
        let source = PhotoSource::Original { path: &photo, metadata: &metadata, raw: RawProcess::Plain };
        for (text, from) in [(&short, 600), (&wide, 60)] {
            let copy = PhotoCopy { text: Some(text), ..PhotoCopy::default() };
            media.copy_photo(source, copy, &out).await.expect("drawn");
            let named = photo.display();
            let plain = measure(dir.path(), "avg", &out, [0, 0, 800, 500]);
            // ffmpeg writes this grey a little darker with 16 bits.
            assert!((plain - 100.0).abs() < 3.0, "{named}: {plain} above the text");
            let even = measure(dir.path(), "deviate", &out, [0, 0, 800, 500]);
            assert!(even < 1.0, "{named}: {even} above the text");
            // White letters on their dark shadow.
            let lettered = measure(dir.path(), "deviate", &out, [from, 565, 785 - from, 20]);
            assert!(lettered > 20.0, "{named}: {lettered} in the text");
        }
    }
}

#[tokio::test]
async fn a_made_picture_that_stays_as_it_is_is_not_drawn_again() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let made = grey(dir.path(), "made.jpg", (320, 240), &[]);
    let out = dir.path().join("copy.jpg");
    media.copy_photo(PhotoSource::Made(&made), PhotoCopy::default(), &out).await.expect("copied");
    assert_eq!(std::fs::read(&out).expect("readable"), std::fs::read(&made).expect("readable"));

    let credit = Credit { artist: Some("Anna Müller\n-GPSLatitude=1".into()), copyright: Some(" © 2024 ".into()) };
    let taken = Some((date(2024, 7, 1).at(12, 30, 5, 120_000_000), None));
    let facts = Facts { taken, credit: Some(&credit), ..Facts::default() };
    media.copy_photo(PhotoSource::Made(&made), PhotoCopy { facts, ..PhotoCopy::default() }, &out).await.expect("made");
    let read = media.read(&out).await.expect("readable");
    assert_eq!(read.raw["IFD0:Artist"], "Anna Müller -GPSLatitude=1");
    assert_eq!(read.raw["IFD0:Copyright"], "© 2024");
    let time = read.parsed.capture_time.expect("a time");
    assert_eq!((time.local, time.offset), (date(2024, 7, 1).at(12, 30, 5, 120_000_000), None));
    assert_eq!(read.parsed.gps, None);
}

#[tokio::test]
async fn a_photo_that_cannot_be_drawn_leaves_no_copy() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let photo = grey(dir.path(), "photo.jpg", (800, 600), &["-vf", "noise=alls=60"]);
    let metadata = media.read(&photo).await.expect("readable");
    let bytes = std::fs::read(&photo).expect("readable");
    std::fs::write(&photo, &bytes[..bytes.len() / 2]).expect("written");
    let out = dir.path().join("copy.jpg");
    for edge in [None, Some(2048)] {
        let source = PhotoSource::Original { path: &photo, metadata: &metadata, raw: RawProcess::Plain };
        let result = media.copy_photo(source, PhotoCopy { edge, ..PhotoCopy::default() }, &out).await;
        assert!(matches!(result, Err(Error::Failed { .. })), "{result:?}");
        assert!(!out.exists());
    }
}

/// Four seconds of film that tell a place wherever that is possible.
fn film(dir: &Path, name: &str, codec: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let mut args = vec!["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25"];
    args.extend(["-f", "lavfi", "-i", "sine=frequency=440", "-t", "4", "-g", "25"]);
    args.extend(["-metadata", "com.apple.quicktime.location.ISO6709=+47.4999+008.7245/"]);
    args.extend(["-metadata", "title=Winterthur", "-movflags", "use_metadata_tags"]);
    tool("ffmpeg", args.iter().chain(codec).map(OsStr::new).chain([path.as_os_str()]));
    path
}

const H264: [&str; 4] = [
    "-c:v",
    "libx264",
    "-bsf:v",
    "h264_metadata=sei_user_data=\
     17ee8c60-f84d-11d9-8cd6-0800200c9a66+MDPM47.4999Winterthur",
];
/// This encoder writes about itself where a camera could write about the place.
const HEVC: [&str; 6] = ["-c:v", "libx265", "-x265-params", "log-level=none", "-tag:v", "hvc1"];
const SECRETS: [&str; 4] = ["47.4999", "8.7245", "Winterthur", "x265 (build"];

fn secrets(path: &Path) -> Vec<&'static str> {
    let bytes = std::fs::read(path).expect("readable");
    SECRETS.into_iter().filter(|word| bytes.windows(word.len()).any(|window| window == word.as_bytes())).collect()
}

#[tokio::test]
async fn a_copied_video_has_the_streams_and_none_of_what_the_camera_says() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let local = date(2024, 1, 24).at(15, 50, 14, 0);
    let facts = VideoFacts { recorded: Some(Recorded { local, offset: None }), position: None };
    let part = Cut { start: Duration::from_secs(1), end: Duration::from_secs(3) };
    for (name, codec, told) in
        [("avc.mp4", &H264[..], 3), ("hevc.mov", &HEVC, 4), ("plain.mp4", &["-c:v", "libx264", "-an"], 3)]
    {
        let source = film(dir.path(), name, codec);
        assert!(secrets(&source).len() >= told, "{name} tells {:?}", secrets(&source));
        let probe = media.probe(&source, None).await.expect("probed");
        for (cut, seconds) in [(None, 4), (Some(part), 2)] {
            let copy = dir.path().join("copy.mp4");
            let format = media.copy_video(&source, &probe, cut, facts, &copy).await.expect("copied");
            assert_eq!(format, Some(CopyFormat::Mp4));
            assert_eq!(secrets(&copy), [""; 0], "{name}");
            let made = media.probe(&copy, None).await.expect("probed");
            assert_eq!((&made.video_codec, &made.audio_codec), (&probe.video_codec, &probe.audio_codec));
            assert_eq!(made.duration.expect("a length").as_secs_f64().round(), f64::from(seconds), "{name}");
            // It still plays from the beginning to the end.
            tool(
                "ffmpeg",
                ["-v", "error", "-xerror", "-i"]
                    .map(OsStr::new)
                    .into_iter()
                    .chain([copy.as_os_str()])
                    .chain(["-f", "null", "-"].map(OsStr::new)),
            );
            let time = media.read(&copy).await.expect("readable").parsed.capture_time.expect("a time");
            assert_eq!((time.local, time.offset), (local, None), "{name}");
        }
        let copy = dir.path().join("light.mp4");
        if name != "hevc.mov" {
            media.copy_light_video(&source, facts, &copy).await.expect("copied");
            assert_eq!(secrets(&copy), [""; 0], "{name}");
        }
    }
}

#[tokio::test]
async fn a_bare_video_plays_as_before_and_tells_nothing() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let light = film(dir.path(), "light.mp4", &H264);
    let bytes = std::fs::read(&light).expect("readable");
    let around = dir.path().join("photo.jpg");
    std::fs::write(&around, [b"47.4999 before".as_slice(), &bytes, b"Winterthur"].concat()).expect("written");
    let clip = Clip { offset: 14, length: bytes.len() as u64 };
    // Cut on a phone: what lies before the beginning is still there, and no key frame comes after it to begin with.
    let (sparse, cut) =
        (film(dir.path(), "sparse.mp4", &[&H264[..], &["-g", "300"]].concat()), dir.path().join("c.mp4"));
    let args = ["-v", "error", "-ss", "1.5", "-i"].map(OsStr::new).into_iter().chain([sparse.as_os_str()]);
    let rest = ["-c", "copy", "-map_metadata", "0", "-movflags", "use_metadata_tags"].map(OsStr::new);
    tool("ffmpeg", args.chain(rest).chain([cut.as_os_str()]));
    for (source, clip, seconds) in [(&light, None, 4.0), (&around, Some(clip), 4.0), (&cut, None, 2.5)] {
        let named = source.display();
        assert_eq!(secrets(source).len(), 3, "{named}");
        let probe = media.probe(source, clip).await.expect("probed");
        assert!(probe.is_light(), "{named}");
        let out = dir.path().join("bare.mp4");
        media.copy_bare_video(source, clip, &probe, &out).await.expect("copied");
        assert_eq!(secrets(&out), [""; 0], "{named}");
        assert_eq!(media.read(&out).await.expect("readable").parsed.capture_time, None, "{named}");
        let made = media.probe(&out, None).await.expect("probed");
        assert!(made.is_light(), "{named}");
        let length = made.duration.expect("a length").as_secs_f64();
        assert!((length - seconds).abs() < 0.15, "{named}: {length}");
    }
}

#[tokio::test]
async fn a_video_tells_its_place_and_offset_when_it_is_to() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let source = film(dir.path(), "film.mp4", &["-c:v", "libx264"]);
    let probe = media.probe(&source, None).await.expect("probed");
    let recorded = Recorded { local: date(2024, 1, 24).at(15, 50, 14, 0), offset: Offset::from_seconds(19_800).ok() };
    for (altitude, longitude) in [(Some(12.5), -70.25), (None, 8.5)] {
        let position = Some(Coordinates { latitude: -33.125, longitude, altitude });
        let copy = dir.path().join("copy.mp4");
        let facts = VideoFacts { recorded: Some(recorded), position };
        media.copy_video(&source, &probe, None, facts, &copy).await.expect("copied").expect("a file");
        let read = media.read(&copy).await.expect("readable").parsed;
        let time = read.capture_time.expect("a time");
        assert_eq!(
            (time.local, time.offset, time.source),
            (recorded.local, recorded.offset, CaptureTimeSource::Offset)
        );
        let gps = read.gps.expect("a place");
        assert!((gps.latitude + 33.125).abs() < 1e-3 && (gps.longitude - longitude).abs() < 1e-3, "{gps:?}");
    }
}

#[tokio::test]
async fn a_video_of_which_little_is_known_is_not_copied() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let copy = dir.path().join("copy.mp4");
    for (name, codec) in [("old.mp4", &["-c:v", "mpeg4"][..]), ("other.mkv", &["-c:v", "libx264"])] {
        let source = film(dir.path(), name, codec);
        let probe = media.probe(&source, None).await.expect("probed");
        let made = media.copy_video(&source, &probe, None, VideoFacts::default(), &copy).await.expect("looked at");
        assert_eq!((made, copy.exists()), (None, false), "{name}");
    }
    assert!(elea_media::copies_codec(&VideoCodec::Other("prores".into())));
    assert!(!elea_media::copies_codec(&VideoCodec::Av1));
}

/// So that a field nobody thought of is seen, everything exiftool finds is held against what a copy may tell.
#[tokio::test]
async fn a_copy_tells_what_it_is_told_to_and_nothing_else() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let photo = grey(dir.path(), "photo.jpg", (320, 240), &[]);
    let tags =
        ["-q", "-GPSLatitude=47.4999", "-XMP-photoshop:City=Winterthur", "-IPTC:City=Winterthur", "-Comment=8.7245"];
    tool("exiftool", tags.map(OsStr::new).into_iter().chain([photo.as_os_str()]));
    let metadata = media.read(&photo).await.expect("readable");
    let out = dir.path().join("copy.jpg");
    let source = PhotoSource::Original { path: &photo, metadata: &metadata, raw: RawProcess::Plain };
    media.copy_photo(source, PhotoCopy { edge: Some(2048), ..PhotoCopy::default() }, &out).await.expect("drawn");
    let read = media.read(&out).await.expect("readable").raw;
    let beside: Vec<(&String, &Value)> = read
        .iter()
        .filter(|(name, _)| !["ExifTool:", "File:", "Composite:", "JFIF:"].iter().any(|group| name.starts_with(group)))
        .collect();
    assert_eq!(beside, []);
    assert!(!read.contains_key("File:Comment"));
    assert_eq!(secrets(&out), [""; 0]);
}
