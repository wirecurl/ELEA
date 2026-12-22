//! Runs the real tools (exiftool, vips, ffmpeg, ffprobe) against fixtures they make themselves.
//! The tools must be installed; a missing one fails the tests.

use std::ffi::OsStr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;

use elea_media::{CaptureTimeSource, Error, Limits, Media, MediaKind, Tool, Tools};
use jiff::civil::date;
use jiff::tz::Offset;

fn media() -> Media {
    Media::new(Tools::default(), Limits::for_resources(None, NonZeroUsize::MIN.saturating_add(1)))
}

fn tool<S: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = S>) {
    let output = Command::new(program).args(args).output().unwrap_or_else(|error| {
        panic!("{program} could not run ({error}); the media tests need exiftool, vips, ffmpeg and ffprobe")
    });
    assert!(output.status.success(), "{program} failed: {}", String::from_utf8_lossy(&output.stderr));
}

/// A detailed test picture from ffmpeg; the extension picks the format.
fn picture(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
    let path = dir.join(name);
    let source = format!("testsrc2=size={width}x{height}");
    let args = ["-v", "error", "-y", "-f", "lavfi", "-i", &source, "-frames:v", "1", "-update", "1", "-q:v", "2"];
    tool("ffmpeg", args.iter().map(OsStr::new).chain([path.as_os_str()]));
    path
}

fn write_tags(path: &Path, tags: &[&str]) {
    tool(
        "exiftool",
        ["-q", "-overwrite_original"]
            .iter()
            .map(OsStr::new)
            .chain(tags.iter().map(OsStr::new))
            .chain([path.as_os_str()]),
    );
}

#[tokio::test]
async fn a_jpeg_with_offset_reads_its_capture_time_and_camera() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = picture(dir.path(), "offset.jpg", 320, 240);
    write_tags(
        &path,
        &[
            "-DateTimeOriginal=2024:03:31 02:30:00",
            "-SubSecTimeOriginal=050",
            "-OffsetTimeOriginal=+05:45",
            "-Make=Canon",
            "-Model=Canon EOS R5",
            "-SerialNumber=0123",
            "-ImageUniqueID=abc123",
        ],
    );
    let metadata = media().read(&path).await.expect("readable");
    let parsed = metadata.parsed;
    assert_eq!((parsed.kind, parsed.width, parsed.height), (MediaKind::Image, Some(320), Some(240)));
    let time = parsed.capture_time.expect("a capture time");
    assert_eq!(time.local, date(2024, 3, 31).at(2, 30, 0, 50_000_000));
    assert_eq!(time.offset, Some(Offset::from_seconds(5 * 3600 + 45 * 60).expect("in range")));
    assert_eq!(time.source, CaptureTimeSource::Offset);
    assert_eq!(parsed.serial_number.as_deref(), Some("0123"));
    assert_eq!(parsed.image_unique_id.as_deref(), Some("abc123"));
    assert!(parsed.names_camera());
    assert!(!metadata.raw.keys().any(|key| key.starts_with("System:") || key == "SourceFile"), "no file system facts");
    assert!(metadata.raw.contains_key("ExifIFD:DateTimeOriginal"));
}

#[tokio::test]
async fn a_jpeg_with_only_gps_takes_the_offset_of_its_position() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = picture(dir.path(), "gps.jpg", 320, 240);
    write_tags(
        &path,
        &[
            "-DateTimeOriginal=2024:07:01 12:00:00",
            "-GPSLatitude=52.52",
            "-GPSLatitudeRef=N",
            "-GPSLongitude=13.40",
            "-GPSLongitudeRef=E",
        ],
    );
    let parsed = media().read(&path).await.expect("readable").parsed;
    let gps = parsed.gps.expect("a position");
    assert!((gps.latitude - 52.52).abs() < 1e-6 && (gps.longitude - 13.40).abs() < 1e-6);
    let time = parsed.capture_time.expect("a capture time");
    assert_eq!(
        (time.offset, time.source),
        (Some(Offset::from_seconds(7200).expect("in range")), CaptureTimeSource::Gps)
    );
}

#[tokio::test]
async fn a_jpeg_without_offset_or_position_keeps_local_time() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = picture(dir.path(), "local.jpg", 320, 240);
    write_tags(&path, &["-DateTimeOriginal=2010:01:02 03:04:05"]);
    let parsed = media().read(&path).await.expect("readable").parsed;
    let time = parsed.capture_time.expect("a capture time");
    assert_eq!(
        (time.local, time.offset, time.source),
        (date(2010, 1, 2).at(3, 4, 5, 0), None, CaptureTimeSource::Local)
    );
    assert!(!parsed.names_camera());
}

#[tokio::test]
async fn files_that_are_not_media_fail_with_typed_errors() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();

    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "just text\n").expect("writable");
    let result = media.read(&text).await;
    assert!(matches!(&result, Err(Error::Unsupported { mime_type }) if mime_type == "text/plain"), "{result:?}");

    let noise = dir.path().join("noise.bin");
    let mut state = 0x2545_f491_u32;
    let bytes: Vec<u8> = (0..4096)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect();
    std::fs::write(&noise, bytes).expect("writable");
    assert!(matches!(media.read(&noise).await, Err(Error::Unreadable { .. })));

    let missing = dir.path().join("missing.jpg");
    assert!(
        matches!(media.read(&missing).await, Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound)
    );
    assert!(matches!(media.read(dir.path()).await, Err(Error::NotAFile { .. })));

    let still = picture(dir.path(), "still.jpg", 64, 64);
    // The process survives failures and keeps answering.
    assert!(media.read(&still).await.is_ok());
}

#[tokio::test]
async fn a_missing_exiftool_is_reported_by_name() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let picture = picture(dir.path(), "picture.jpg", 64, 64);
    let tools = Tools { exiftool: dir.path().join("nowhere"), ..Tools::default() };
    let absent = Media::new(tools, media().limits());
    assert!(matches!(absent.read(&picture).await, Err(Error::ToolMissing { tool: Tool::ExifTool, .. })));
}
