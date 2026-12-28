//! Runs the real tools (exiftool, vips, ffmpeg, ffprobe) against fixtures they make themselves.
//! The tools must be installed; a missing one fails the tests.

use std::ffi::OsStr;
use std::num::NonZeroUsize;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use elea_media::{
    AudioCodec, CaptureTimeSource, Confine, Container, Error, Hdr, Limits, Media, MediaKind, Orientation, Playback,
    Renditions, Tool, Tools, Trait, VideoCodec, Workplaces, needs_transcode,
};
use jiff::civil::date;
use jiff::tz::Offset;
use tempfile::TempDir;

mod script;

fn confine() -> Confine {
    Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs")
}

/// Test files lie in the same place, so a rename reaches them.
fn workplaces() -> Workplaces {
    Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() }
}

fn media() -> Media {
    Media::new(
        Tools::default(),
        Limits::for_resources(None, NonZeroUsize::MIN.saturating_add(1)),
        confine(),
        workplaces(),
    )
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

fn video(dir: &Path, name: &str, codec_args: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30"];
    args.extend(["-f", "lavfi", "-i", "sine=frequency=440", "-t", "2"]);
    args.extend(codec_args);
    tool("ffmpeg", args.iter().map(OsStr::new).chain([path.as_os_str()]));
    path
}

struct Out {
    dir: TempDir,
    thumbnail: PathBuf,
    preview: PathBuf,
}

impl Out {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        Self { thumbnail: dir.path().join("thumbnail.jpg"), preview: dir.path().join("preview.jpg"), dir }
    }

    fn renditions(&self) -> Renditions<'_> {
        Renditions { thumbnail: &self.thumbnail, preview: &self.preview }
    }

    /// The temporary files beside the outputs must be gone after every call.
    fn leftovers(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.dir.path())
            .expect("readable")
            .map(|entry| entry.expect("an entry").path())
            .filter(|path| path != &self.thumbnail && path != &self.preview)
            .collect()
    }
}

async fn size(media: &Media, path: &Path) -> (Option<u32>, Option<u32>) {
    let parsed = media.read(path).await.expect("the output is readable").parsed;
    assert_eq!((parsed.mime_type.as_str(), parsed.orientation), ("image/jpeg", Orientation::Normal));
    (parsed.width, parsed.height)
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
async fn a_rotated_image_is_rendered_upright() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let rotated = picture(dir.path(), "rotated.jpg", 600, 400);
    let upright = dir.path().join("upright.jpg");
    tool("vips", [OsStr::new("rot"), rotated.as_os_str(), upright.as_os_str(), OsStr::new("d90")]);
    write_tags(&rotated, &["-Orientation#=6"]);

    let media = media();
    let metadata = media.read(&rotated).await.expect("readable");
    assert_eq!(metadata.parsed.orientation, Orientation::Rotate90);
    assert_eq!((metadata.parsed.width, metadata.parsed.height), (Some(400), Some(600)));

    let out = Out::new();
    let from_exif = media.render_image(&rotated, &metadata, out.renditions()).await.expect("renders");
    assert_eq!(size(&media, &out.preview).await, (Some(400), Some(600)), "never enlarged");
    assert_eq!(size(&media, &out.thumbnail).await, (Some(341), Some(512)));
    assert!(out.leftovers().is_empty(), "{:?}", out.leftovers());

    let upright_metadata = media.read(&upright).await.expect("readable");
    let other = Out::new();
    let from_pixels = media.render_image(&upright, &upright_metadata, other.renditions()).await.expect("renders");
    assert!(from_exif.perceptual_hash.distance(from_pixels.perceptual_hash) <= 4);
    assert_eq!(from_exif.thumbhash.len(), from_pixels.thumbhash.len());

    let plain = picture(dir.path(), "plain.jpg", 600, 400);
    let plain_metadata = media.read(&plain).await.expect("readable");
    let unrotated = Out::new();
    let from_plain = media.render_image(&plain, &plain_metadata, unrotated.renditions()).await.expect("renders");
    assert!(from_exif.perceptual_hash.distance(from_plain.perceptual_hash) > 10);
}

#[tokio::test]
async fn a_large_png_without_metadata_is_shrunk_and_flattened() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("alpha.png");
    let args = ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=3000x1000", "-frames:v", "1"];
    let alpha = ["-vf", "format=rgba,colorchannelmixer=aa=0.5", "-update", "1"];
    tool("ffmpeg", args.iter().chain(&alpha).map(OsStr::new).chain([path.as_os_str()]));

    let media = media();
    let metadata = media.read(&path).await.expect("readable");
    assert_eq!((metadata.parsed.mime_type.as_str(), metadata.parsed.capture_time), ("image/png", None));
    assert!(!metadata.parsed.names_camera());
    let out = Out::new();
    let rendered = media.render_image(&path, &metadata, out.renditions()).await.expect("renders");
    assert_eq!(size(&media, &out.preview).await, (Some(2048), Some(683)));
    assert_eq!(size(&media, &out.thumbnail).await, (Some(512), Some(171)));
    let aspect = thumbhash::thumb_hash_to_approximate_aspect_ratio(&rendered.thumbhash).expect("a valid thumbhash");
    assert!(aspect > 2.5, "a thumbhash keeps the 3:1 shape roughly: {aspect}");
}

#[tokio::test]
async fn heic_and_avif_render() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = picture(dir.path(), "source.png", 640, 480);
    let media = media();
    for (name, mime_type) in [("image.heic", "image/heic"), ("image.avif", "image/avif")] {
        let path = dir.path().join(name);
        tool("vips", [OsStr::new("copy"), source.as_os_str(), path.as_os_str()]);
        let metadata = media.read(&path).await.expect("readable");
        assert_eq!(metadata.parsed.mime_type, mime_type);
        let out = Out::new();
        media.render_image(&path, &metadata, out.renditions()).await.expect("renders");
        assert_eq!(size(&media, &out.preview).await, (Some(640), Some(480)), "{name}");

        let alone = Out::new();
        media.render_preview(&path, &metadata, &alone.preview).await.expect("renders");
        assert_eq!(std::fs::read(&alone.preview).expect("preview"), std::fs::read(&out.preview).expect("preview"));
        assert!(!alone.thumbnail.exists() && alone.leftovers().is_empty(), "{:?}", alone.leftovers());
    }
}

#[tokio::test]
async fn files_of_strangers_are_read_and_rendered_like_others() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let strangers = media().for_strangers();
    let source = picture(dir.path(), "source.png", 640, 480);
    let mut photos = vec![source.clone()];
    for name in ["image.jpg", "image.webp", "image.heic", "image.avif"] {
        let path = dir.path().join(name);
        tool("vips", [OsStr::new("copy"), source.as_os_str(), path.as_os_str()]);
        photos.push(path);
    }
    for photo in photos {
        let metadata = strangers.read(&photo).await.expect("readable");
        let out = Out::new();
        strangers.render_image(&photo, &metadata, out.renditions()).await.expect("renders");
        assert_eq!(size(&media(), &out.preview).await, (Some(640), Some(480)), "{}", photo.display());
        assert_eq!(out.leftovers(), Vec::<PathBuf>::new());
    }
    for (name, codec) in [("h264.mp4", "libx264"), ("hevc.mov", "libx265"), ("old.3gp", "mpeg4")] {
        let clip = video(dir.path(), name, &["-c:v", codec, "-pix_fmt", "yuv420p", "-c:a", "aac"]);
        let probe = strangers.probe(&clip, None).await.expect("probes");
        assert_eq!((probe.width, probe.height), (320, 240), "{name}");
        let out = Out::new();
        strangers.render_video(&clip, &probe, out.renditions()).await.expect("a poster");
        assert_eq!(size(&media(), &out.thumbnail).await, (Some(320), Some(240)), "{name}");
    }
}

#[tokio::test]
async fn files_of_strangers_reach_no_other_decoder_and_no_other_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let strangers = media().for_strangers();
    let matroska = video(dir.path(), "clip.mkv", &["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
    let rare = video(dir.path(), "rare.mov", &["-c:v", "prores", "-c:a", "aac"]);
    let secret = video(dir.path(), "secret.mp4", &["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
    let playlist = dir.path().join("playlist.mp4");
    let entry = format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\n{}\n#EXT-X-ENDLIST\n", secret.display());
    std::fs::write(&playlist, entry).expect("written");

    for refused in [&matroska, &rare, &playlist] {
        let probed = strangers.probe(refused, None).await;
        assert!(probed.is_err(), "{}: {probed:?}", refused.display());
    }

    let drawing = dir.path().join("drawing.svg");
    std::fs::write(&drawing, r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"/>"#).expect("written");
    let metadata = media().read(&picture(dir.path(), "any.jpg", 64, 64)).await.expect("readable");
    let out = Out::new();
    let rendered = strangers.render_image(&drawing, &metadata, out.renditions()).await;
    assert!(matches!(rendered, Err(Error::Failed { tool: Tool::Vips, .. })), "{rendered:?}");
    let mut raw = metadata;
    raw.parsed.camera_raw = true;
    let rendered = strangers.render_image(&drawing, &raw, out.renditions()).await;
    assert!(matches!(rendered, Err(Error::Unsupported { .. })), "{rendered:?}");
}

#[tokio::test]
async fn hostile_file_names_stay_file_names() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // vips would read `[shrink=8]` as load options, every tool a leading `-` as an option.
    let path = picture(dir.path(), "picture.jpg", 800, 600);
    let hostile = dir.path().join("-o concat:x [shrink=8].jpg");
    std::fs::rename(&path, &hostile).expect("renamed");
    let media = media();
    let metadata = media.read(&hostile).await.expect("readable");
    let out = Out::new();
    media.render_image(&hostile, &metadata, out.renditions()).await.expect("renders");
    assert_eq!(size(&media, &out.preview).await, (Some(800), Some(600)));

    let unloadable = dir.path().join("picture [shrink=8]");
    std::fs::rename(&hostile, &unloadable).expect("renamed");
    let result = media.render_image(&unloadable, &metadata, out.renditions()).await;
    assert!(matches!(result, Err(Error::UnsafePath { .. })), "{result:?}");

    let clip = video(dir.path(), "clip.mp4", &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
    let hostile_clip = dir.path().join("-i concat:a.mp4 [1]");
    std::fs::rename(&clip, &hostile_clip).expect("renamed");
    let probe = media.probe(&hostile_clip, None).await.expect("probes");
    let out = Out::new();
    media.render_video(&hostile_clip, &probe, out.renditions()).await.expect("renders");
}

#[tokio::test]
async fn a_rotated_video_is_probed_rendered_and_transcoded() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = video(dir.path(), "rotated.mp4", &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
    write_tags(&path, &["-Rotation=90"]);
    let media = media();

    let metadata = media.read(&path).await.expect("readable");
    assert_eq!((metadata.parsed.kind, metadata.parsed.orientation), (MediaKind::Video, Orientation::Rotate90));
    assert_eq!((metadata.parsed.width, metadata.parsed.height), (Some(240), Some(320)));
    let fields = metadata.parsed.video.expect("video fields");
    assert_eq!(fields.codec.as_deref(), Some("avc1"));
    assert!(fields.duration.is_some_and(|duration| duration.as_secs_f64() > 1.9));

    let probe = media.probe(&path, None).await.expect("probes");
    assert_eq!((probe.width, probe.height, probe.rotation), (240, 320, 90));
    assert_eq!(
        (&probe.video_codec, &probe.audio_codec, &probe.container),
        (&VideoCodec::H264, &Some(AudioCodec::Aac), &Container::Mp4)
    );
    let browser = Playback { video: vec![VideoCodec::H264], audio: vec![AudioCodec::Aac] };
    assert!(!needs_transcode(&probe, &browser));

    let out = Out::new();
    media.render_video(&path, &probe, out.renditions()).await.expect("renders");
    assert_eq!(size(&media, &out.preview).await, (Some(240), Some(320)));
    assert!(out.leftovers().is_empty(), "{:?}", out.leftovers());

    let transcode = dir.path().join("transcode.mp4");
    media.transcode(&path, None, &probe, &transcode).await.expect("transcodes");
    let result = media.probe(&transcode, None).await.expect("probes");
    assert_eq!((result.width, result.height, result.rotation), (240, 320, 90), "the picture is kept as it is");
    assert_eq!((&result.video_codec, &result.audio_codec), (&VideoCodec::H264, &Some(AudioCodec::Aac)));
}

/// The key frames of a video, in seconds from its start.
fn key_frames(path: &Path) -> Vec<f64> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v", "-skip_frame", "nokey"])
        .args(["-show_entries", "frame=pts_time", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    let text = String::from_utf8(output.stdout).expect("text");
    text.lines().map(|line| line.trim_end_matches(',').parse().expect("a time")).collect()
}

/// Noise at 60 frames a second, which takes far more bits than a light version may have.
fn heavy_video(dir: &Path, name: &str, size: &str, codec_args: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let source = format!("testsrc2=size={size}:rate=120,noise=alls=60:allf=t+u");
    let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &source, "-f", "lavfi", "-i", "sine", "-t", "5"];
    args.extend(["-pix_fmt", "yuv420p", "-preset", "ultrafast"]);
    args.extend(codec_args);
    tool("ffmpeg", args.iter().map(OsStr::new).chain([path.as_os_str()]));
    path
}

#[tokio::test]
async fn a_heavy_video_becomes_light() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = heavy_video(
        dir.path(),
        "heavy.mov",
        "640x360",
        &["-c:v", "libx264", "-g", "600", "-c:a", "pcm_s16le", "-metadata", "location=+48.1+011.5/"],
    );
    let media = media();
    let probe = media.probe(&path, None).await.expect("probes");
    assert!(!probe.is_light());
    assert_eq!((probe.size, probe.index_last), (std::fs::metadata(&path).ok().map(|file| file.len()), true));

    let light = dir.path().join("light.mp4");
    media.transcode(&path, None, &probe, &light).await.expect("transcodes");

    let result = media.probe(&light, None).await.expect("probes");
    assert!(result.is_light() && !result.index_last, "{result:?}");
    assert_eq!(result.audio_codec, Some(AudioCodec::Aac));
    assert!(result.frame_rate.is_some_and(|rate| (rate - 60.0).abs() < 0.5), "{:?}", result.frame_rate);
    let seconds = result.duration.expect("a duration").as_secs_f64();
    let bit_rate = std::fs::metadata(&light).expect("made").len() * 8 / 5;
    assert!((seconds - 5.0).abs() < 0.2 && bit_rate < 3_200_000, "{bit_rate} bits a second over {seconds} s");
    assert!(key_frames(&light).windows(2).all(|pair| pair[1] - pair[0] <= 2.05), "{:?}", key_frames(&light));
    let raw = media.read(&light).await.expect("readable").raw;
    assert!(!raw.keys().any(|key| key.contains("GPS")), "nothing of where it was taken: {raw:?}");
}

#[tokio::test]
async fn a_light_picture_is_kept_with_its_turn_and_shape_when_only_the_rest_is_heavy() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let video = |name: &str, key_frames: &str| {
        let path = video(
            dir.path(),
            name,
            &[
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-g",
                key_frames,
                "-t",
                "8",
                "-vf",
                "setsar=4/3",
                "-c:a",
                "pcm_s16le",
            ],
        );
        write_tags(&path, &["-Rotation=90"]);
        path
    };
    // The picture as it is decoded, before it is turned.
    let picture = |path: &Path| {
        let args = ["-v", "error", "-noautorotate", "-i"].map(OsStr::new);
        let output = Command::new("ffmpeg")
            .args(args)
            .arg(path)
            .args(["-map", "0:v", "-f", "md5", "-"])
            .output()
            .expect("ffmpeg runs");
        output.stdout
    };

    for (name, distance, kept) in [("close.mov", "30", true), ("far.mov", "250", false)] {
        let path = video(name, distance);
        let probe = media.probe(&path, None).await.expect("probes");
        assert_eq!((probe.width, probe.height, probe.rotation), (240, 320, 90));
        let light = dir.path().join(format!("{name}.mp4"));

        media.transcode(&path, None, &probe, &light).await.expect("transcodes");

        let result = media.probe(&light, None).await.expect("probes");
        assert!(result.is_light(), "{result:?}");
        assert_eq!((result.width, result.height), (240, 320), "{name}");
        assert_eq!(result.rotation, if kept { 90 } else { 0 }, "{name}");
        assert_eq!(picture(&light) == picture(&path), kept, "{name}");
        assert_eq!(shape(&light), if kept { "4:3" } else { "3:4" }, "{name}: its pixels are not square");
    }
}

/// How wide the pixels of a video are for their height.
fn shape(path: &Path) -> String {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v", "-show_entries", "stream=sample_aspect_ratio", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    String::from_utf8(output.stdout).expect("text").trim().trim_end_matches(',').to_owned()
}

/// The tools with `script` in place of ffmpeg.
fn with_ffmpeg(dir: &Path, script: &str) -> Tools {
    let ffmpeg = dir.join("ffmpeg");
    script::write(&ffmpeg, &format!("#!/bin/sh\n{script}\n"));
    Tools { ffmpeg, ..Tools::default() }
}

#[tokio::test]
async fn unfinished_work_lies_among_the_drafts_until_it_is_given_up() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let clip = video(dir.path(), "clip.mov", &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"]);
    let probe = media().probe(&clip, None).await.expect("probes");
    // It begins with its last argument, the file to make, and does not come to an end.
    let tools = with_ffmpeg(dir.path(), "for file; do :; done; echo half > \"${file#file:}\"; exec sleep 60");
    let drafts = dir.path().join("derived/drafts");
    let places = Workplaces { drafts: drafts.clone(), ..workplaces() };
    let media = Media::new(tools, media().limits(), confine(), places);
    let out = Out::new();
    let light = out.dir.path().join("light.mp4");
    let entries = |dir: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(dir).into_iter().flatten();
        entries.map(|entry| entry.expect("an entry").path()).collect()
    };
    let begun = async {
        while !entries(&drafts).iter().any(|work| work.join("transcode.mp4").exists()) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };

    tokio::select! {
        ended = media.transcode(&clip, None, &probe, &light) => panic!("{ended:?}"),
        () = begun => assert!(out.leftovers().is_empty(), "{:?}", out.leftovers()),
    }

    assert_eq!(entries(&drafts), [] as [PathBuf; 0]);
    assert!(out.leftovers().is_empty(), "{:?}", out.leftovers());
}

#[tokio::test]
async fn only_making_a_light_version_gives_way_to_other_work() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let clip = video(dir.path(), "clip.mov", &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"]);
    let probe = media().probe(&clip, None).await.expect("probes");
    // It tells its niceness as the reason it fails.
    let tools = with_ffmpeg(dir.path(), "nice >&2; exit 1");
    let media = Media::new(tools, media().limits(), confine(), workplaces());
    let niceness = |error: Error| match error {
        Error::Failed { tool: Tool::Ffmpeg, stderr, .. } => stderr.parse::<i32>().expect("a number"),
        other => panic!("{other:?}"),
    };
    let own = Command::new("nice").output().expect("nice runs");
    let own: i32 = String::from_utf8_lossy(&own.stdout).trim().parse().expect("a number");

    let transcode = media.transcode(&clip, None, &probe, &dir.path().join("light.mp4")).await;
    let poster = media.render_video(&clip, &probe, Out::new().renditions()).await;

    assert_eq!(niceness(transcode.expect_err("it fails")), (own + 19).min(19));
    assert_eq!(niceness(poster.expect_err("it fails")), own);
}

#[tokio::test]
async fn an_hdr_video_is_tone_mapped() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = video(
        dir.path(),
        "hdr.mov",
        &[
            "-c:v",
            "libx265",
            "-pix_fmt",
            "yuv420p10le",
            "-x265-params",
            "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc",
            "-c:a",
            "aac",
        ],
    );
    let media = media();
    let probe = media.probe(&path, None).await.expect("probes");
    assert_eq!((probe.hdr, &probe.video_codec), (Some(Hdr::Hlg), &VideoCodec::Hevc));
    assert!(needs_transcode(&probe, &Playback { video: vec![VideoCodec::H264], audio: vec![AudioCodec::Aac] }));
    let out = Out::new();
    media.render_video(&path, &probe, out.renditions()).await.expect("renders");
    let transcode = dir.path().join("transcode.mp4");
    media.transcode(&path, None, &probe, &transcode).await.expect("transcodes");
    let result = media.probe(&transcode, None).await.expect("probes");
    assert_eq!((result.hdr, &result.video_codec), (None, &VideoCodec::H264));
}

#[tokio::test]
async fn a_truncated_jpeg_fails_to_render_with_a_typed_error() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = picture(dir.path(), "whole.jpg", 1600, 1200);
    let bytes = std::fs::read(&path).expect("readable");
    std::fs::write(&path, &bytes[..bytes.len() / 2]).expect("writable");
    let media = media();
    let metadata = media.read(&path).await.expect("the header is still readable");
    let out = Out::new();
    let result = media.render_image(&path, &metadata, out.renditions()).await;
    assert!(matches!(result, Err(Error::Failed { tool: Tool::Vips, .. })), "{result:?}");
    let result = media.render_preview(&path, &metadata, &out.preview).await;
    assert!(matches!(result, Err(Error::Failed { tool: Tool::Vips, .. })), "{result:?}");
    assert!(!out.preview.exists() && !out.thumbnail.exists());
    assert!(out.leftovers().is_empty(), "{:?}", out.leftovers());
}

#[tokio::test]
async fn a_raw_without_a_usable_embedded_jpeg_is_decoded() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = picture(dir.path(), "source.png", 300, 200);
    // A TIFF that exiftool takes for a DNG: no embedded JPEG, and no RAW data a decoder accepts.
    let tiff = dir.path().join("fake.tif");
    tool("vips", [OsStr::new("copy"), source.as_os_str(), tiff.as_os_str()]);
    let path = dir.path().join("fake");
    std::fs::rename(&tiff, &path).expect("renamed");
    write_tags(&path, &["-DNGVersion=1.4.0.0", "-Make=Elea"]);
    let media = media();
    let metadata = media.read(&path).await.expect("readable");
    assert!(metadata.parsed.camera_raw);
    assert_eq!(metadata.parsed.mime_type, "image/x-adobe-dng");
    let out = Out::new();
    let result = media.render_image(&path, &metadata, out.renditions()).await;
    assert!(
        matches!(&result, Err(Error::Failed { tool: Tool::Vips, stderr, .. }) if stderr.contains("magick")),
        "{result:?}"
    );
    assert!(out.leftovers().is_empty(), "{:?}", out.leftovers());
}

/// A DNG that holds `sensor`, the 16-bit values behind a colour filter array, or nothing but a JPEG as its preview.
fn dng(width: u16, height: u16, orientation: u32, sensor: bool, image: &[u8]) -> Vec<u8> {
    let (columns, rows) = (u32::from(width), u32::from(height));
    let number = |tag: u16, value: u32| (tag, 4_u16, 1_u32, value.to_le_bytes().to_vec());
    let bytes =
        |tag: u16, kind: u16, bytes: &[u8]| (tag, kind, u32::try_from(bytes.len()).expect("few"), bytes.to_vec());
    let fractions = |tag: u16, kind: u16, values: &[u32]| {
        let bytes = values.iter().flat_map(|value| [value.to_le_bytes(), 1_u32.to_le_bytes()].concat()).collect();
        (tag, kind, u32::try_from(values.len()).expect("few"), bytes)
    };
    // The position of the image, where the zero is, is filled in once it is known.
    let mut fields = [
        number(254, u32::from(!sensor)),
        number(256, columns),
        number(257, rows),
        number(258, 16),
        number(259, if sensor { 1 } else { 7 }),
        number(262, 32803),
        bytes(271, 2, b"Elea\0"),
        bytes(272, 2, b"Test\0"),
        number(273, 0),
        number(274, orientation),
        number(277, 1),
        number(278, rows),
        number(279, u32::try_from(image.len()).expect("small")),
        (33421, 3, 2, [2, 0, 2, 0].to_vec()),
        bytes(33422, 1, &[0, 1, 1, 2]),
        bytes(50706, 1, &[1, 4, 0, 0]),
        bytes(50708, 2, b"Elea Test\0"),
        number(50717, 0xffff),
        fractions(50721, 10, &[1, 0, 0, 0, 1, 0, 0, 0, 1]),
        fractions(50728, 5, &[1, 1, 1]),
        (50778, 3, 1, vec![21, 0]),
    ];
    let behind = 8 + 2 + 12 * u32::try_from(fields.len()).expect("few") + 4;
    let long: usize = fields.iter().map(|field| field.3.len()).filter(|&length| length > 4).sum();
    fields[8].3 = (behind + u32::try_from(long).expect("small")).to_le_bytes().to_vec();
    let mut file = [b"II*\0".as_slice(), &8_u32.to_le_bytes()].concat();
    let mut more = Vec::new();
    file.extend(u16::try_from(fields.len()).expect("few").to_le_bytes());
    for (tag, kind, count, mut value) in fields {
        file.extend([tag.to_le_bytes(), kind.to_le_bytes()].concat());
        file.extend(count.to_le_bytes());
        if value.len() > 4 {
            file.extend((behind + u32::try_from(more.len()).expect("small")).to_le_bytes());
            more.extend(value);
        } else {
            value.resize(4, 0);
            file.extend(value);
        }
    }
    file.extend([0; 4]);
    [&file, &more, image].concat()
}

#[tokio::test]
async fn a_raw_is_rendered_from_its_sensor_data() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("sensor");
    let samples: Vec<u8> =
        (0..480_u16).flat_map(|y| (0..640).map(move |x| x * 90 + y * 15)).flat_map(u16::to_le_bytes).collect();
    std::fs::write(&path, dng(640, 480, 1, true, &samples)).expect("written");
    let media = media();
    let metadata = media.read(&path).await.expect("readable");
    assert!(metadata.parsed.camera_raw);
    let out = Out::new();
    media.render_image(&path, &metadata, out.renditions()).await.expect("decoded");
    assert_eq!(size(&media, &out.preview).await, (Some(640), Some(480)));
    assert!(out.leftovers().is_empty(), "{:?}", out.leftovers());
}

#[tokio::test]
async fn a_raw_is_rendered_from_its_preview_the_right_way_up() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let photo = picture(dir.path(), "photo.jpg", 640, 480);
    // Which way up the RAW is counts, whatever its preview says.
    for (in_raw, in_preview) in [(1, None), (6, None), (6, Some(6)), (6, Some(3)), (1, Some(3))] {
        let path = dir.path().join("raw");
        let preview = dir.path().join("preview.jpg");
        std::fs::copy(&photo, &preview).expect("copied");
        if let Some(orientation) = in_preview {
            write_tags(&preview, &[&format!("-Orientation#={orientation}")]);
        }
        let jpeg = std::fs::read(&preview).expect("readable");
        std::fs::write(&path, dng(640, 480, in_raw, false, &jpeg)).expect("written");
        write_tags(&preview, &[&format!("-Orientation#={in_raw}")]);

        let [from_raw, expected] = [&path, &preview].map(|path| {
            let media = &media;
            async move {
                let metadata = media.read(path).await.expect("readable");
                let out = Out::new();
                let rendered = media.render_image(path, &metadata, out.renditions()).await.expect("renders");
                (metadata.parsed.camera_raw, rendered, std::fs::read(&out.preview).expect("made"))
            }
        });
        let (from_raw, expected) = (from_raw.await, expected.await);
        assert_eq!((from_raw.0, expected.0), (true, false));
        assert!((&from_raw.1, &from_raw.2) == (&expected.1, &expected.2), "{in_raw}, {in_preview:?}");
    }
}

#[tokio::test]
async fn photos_that_browsers_cannot_read_become_jpegs_in_full_size() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    // Larger than any preview.
    let source = picture(dir.path(), "source.jpg", 3000, 2000);
    let wide = dir.path().join("wide.tif");
    let input = [OsStr::new("icc_transform"), source.as_os_str(), wide.as_os_str(), OsStr::new("p3")];
    tool("vips", input.into_iter().chain([OsStr::new("--input-profile"), OsStr::new("srgb")]));
    let raw = dir.path().join("raw");
    std::fs::write(&raw, dng(3000, 2000, 6, false, &std::fs::read(&source).expect("readable"))).expect("written");
    let heic = dir.path().join("photo.heic");
    tool("vips", [OsStr::new("copy"), wide.as_os_str(), heic.as_os_str()]);
    let place = ["-GPSLatitude=47", "-GPSLatitudeRef=N", "-Make=Elea"];
    write_tags(&wide, &[&place[..], &["-Orientation#=6"]].concat());
    write_tags(&heic, &place);

    for (path, expected, has_profile) in [
        (&wide, (Some(2000), Some(3000)), true),
        (&heic, (Some(3000), Some(2000)), true),
        (&raw, (Some(2000), Some(3000)), false),
    ] {
        let out = Out::new();
        let metadata = media.read(path).await.expect("readable");
        media.render_unedited(path, &metadata, &out.preview).await.expect("made");

        let preview = out.preview.with_file_name("wide.jpg");
        assert_eq!(media.render_wide_preview(path, &metadata, &preview).await.expect("made"), has_profile, "{path:?}");
        if has_profile {
            let made = media.read(&preview).await.expect("readable").parsed;
            let fits = |side: Option<u32>| side.map(|side| if side == 3000 { 2048 } else { 1365 });
            assert_eq!((made.width, made.height), (fits(expected.0), fits(expected.1)), "{path:?}");
            std::fs::remove_file(&preview).expect("removed");
        }

        let made = media.read(&out.preview).await.expect("readable");
        assert_eq!(
            (made.parsed.mime_type.as_str(), made.parsed.width, made.parsed.height),
            ("image/jpeg", expected.0, expected.1),
            "{path:?}"
        );
        let has = |group: &str| made.raw.keys().any(|key| key.starts_with(group));
        assert_eq!(has("ICC_Profile:"), has_profile, "{path:?}");
        let told = ["IFD0:", "ExifIFD:", "GPS:", "XMP", "IPTC", "MakerNotes", "Composite:GPS"].map(has);
        assert!(!told.contains(&true), "{:?}", made.raw.keys());
        assert!(out.leftovers().is_empty(), "{:?}", out.leftovers());
    }
}

#[tokio::test]
async fn files_behind_links_and_on_other_disks_are_read() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let memory = tempfile::tempdir_in("/dev/shm").expect("a file system of its own");
    let link = dir.path().join("link.jpg");
    std::os::unix::fs::symlink(picture(memory.path(), "picture.jpg", 640, 480), &link).expect("linked");
    std::os::unix::fs::symlink(memory.path(), dir.path().join("disk")).expect("linked");
    for media in [media(), media().for_strangers()] {
        for path in [&link, &dir.path().join("disk/picture.jpg")] {
            let metadata = media.read(path).await.expect("readable");
            let out = Out::new();
            media.render_image(path, &metadata, out.renditions()).await.expect("renders");
        }
    }
}

#[tokio::test]
async fn what_the_tools_make_is_for_the_server_alone() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let clip = video(dir.path(), "clip.mp4", &["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
    let media = media();
    let probe = media.probe(&clip, None).await.expect("probes");
    let out = Out::new();
    media.render_video(&clip, &probe, out.renditions()).await.expect("renders");
    let transcode = dir.path().join("transcode.mp4");
    media.transcode(&clip, None, &probe, &transcode).await.expect("transcodes");
    for file in [&out.thumbnail, &out.preview, &transcode] {
        assert_eq!(std::fs::metadata(file).expect("made").permissions().mode() & 0o777, 0o600, "{}", file.display());
    }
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
    assert!(matches!(media.probe(&noise, None).await, Err(Error::Failed { tool: Tool::Ffprobe, .. })));

    let missing = dir.path().join("missing.jpg");
    assert!(
        matches!(media.read(&missing).await, Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound)
    );
    assert!(matches!(media.read(dir.path()).await, Err(Error::NotAFile { .. })));

    let still = picture(dir.path(), "still.jpg", 64, 64);
    assert!(
        matches!(media.probe(&still, None).await, Ok(probe) if probe.video_codec == VideoCodec::Other("mjpeg".into()))
    );
    let audio = dir.path().join("tone.m4a");
    let args = ["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440", "-t", "1", "-c:a", "aac"];
    tool("ffmpeg", args.iter().map(OsStr::new).chain([audio.as_os_str()]));
    assert!(matches!(media.probe(&audio, None).await, Err(Error::NoVideoStream)));
    // The process survives failures and keeps answering.
    assert!(media.read(&still).await.is_ok());
}

#[tokio::test]
async fn a_sidecar_is_xmp_by_its_content_whatever_it_is_called() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let body = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
        <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="4"/></rdf:RDF>"#;
    let meta = format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">{body}</x:xmpmeta>"#);
    let entity = r#"<!DOCTYPE x [<!ENTITY secret SYSTEM "file:///etc/hostname">]>"#;
    for (content, accepted) in [
        (meta.clone(), true),
        (format!("\u{feff}{meta}"), true),
        (format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{meta}"), true),
        (format!("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>{meta}<?xpacket end=\"w\"?>"), true),
        (format!("{entity}{meta}"), false),
        ("<?xml version=\"1.0\"?><html/>".to_owned(), false),
        ("just text".to_owned(), false),
    ] {
        let path = dir.path().join("staged");
        std::fs::write(&path, &content).expect("writable");
        let result = media.read_sidecar(&path).await;
        let expected = if accepted {
            matches!(&result, Ok(said) if said.rating == Some(4))
        } else {
            matches!(result, Err(Error::NotXmp))
        };
        assert!(expected, "{result:?}: {content}");
    }
    let still = picture(dir.path(), "still.jpg", 64, 64);
    let renamed = dir.path().join("still.xmp");
    std::fs::rename(still, &renamed).expect("renamed");
    assert!(matches!(media.read_sidecar(&renamed).await, Err(Error::NotXmp)));
}

#[tokio::test]
async fn a_sidecar_says_stars_keywords_and_a_caption() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("staged");
    // The entity names a file, which nobody may read into the caption.
    let content = r#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY secret SYSTEM "file:///proc/version">]>
        <x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
        <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/"
            xmp:Rating="-1" xmp:MetadataDate="2026-12-20T10:00:00.12+01:00">
        <dc:subject><rdf:Bag><rdf:li>Strand</rdf:li><rdf:li>Sonne &amp; Meer</rdf:li></rdf:Bag></dc:subject>
        <dc:title><rdf:Alt><rdf:li xml:lang="x-default">Titel</rdf:li></rdf:Alt></dc:title>
        <dc:description><rdf:Alt><rdf:li xml:lang="de-DE">Zwei Zeilen&#10;&secret;</rdf:li></rdf:Alt></dc:description>
        </rdf:Description></rdf:RDF></x:xmpmeta>"#;
    std::fs::write(&path, content).expect("writable");

    let said = media().read_sidecar(&path).await.expect("a sidecar");

    let keywords: Vec<&str> = said.keywords.iter().map(|keyword| keyword.name.as_str()).collect();
    assert_eq!((said.rating, keywords), (Some(0), vec!["Strand", "Sonne & Meer"]));
    assert_eq!((said.caption.as_deref(), said.written_at), (Some("Zwei Zeilen\n&secret;"), Some(1_797_757_200)));
}

#[tokio::test]
async fn motion_photos_are_known_by_what_exiftool_reports() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let clip_path = video(dir.path(), "clip.mp4", &["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
    let clip = std::fs::read(&clip_path).expect("readable");
    let length = clip.len();
    let motion_photo = format!(
        "-XMP-GContainer:ContainerDirectory=[{{Item={{Mime=image/jpeg,Semantic=Primary}}}},\
         {{Item={{Mime=video/mp4,Semantic=MotionPhoto,Length={length}}}}}]"
    );
    // A Samsung trailer with one entry, the clip.
    let block = [&[0, 0, 0x30, 0x0a, 16, 0, 0, 0], b"MotionPhoto_Data".as_slice(), &clip].concat();
    let size = u32::try_from(block.len()).expect("small").to_le_bytes();
    let entry = [&[0, 0, 0x30, 0x0a], size.as_slice(), &size].concat();
    let directory = [b"SEFH", 107u32.to_le_bytes().as_slice(), &1u32.to_le_bytes(), &entry].concat();
    let trailer = [&block[..], &directory, &24u32.to_le_bytes(), b"SEFT"].concat();
    let video_box = [&(u32::try_from(length).expect("small") + 8).to_be_bytes(), b"mpvd".as_slice(), &clip].concat();

    let cases: [(&str, bool, &[&str], &[u8]); 4] = [
        ("google,,:odd name.jpg", false, &["-XMP-GCamera:MotionPhoto=1", &motion_photo], &clip),
        ("samsung.jpg", false, &[], &trailer),
        ("google.heic", true, &[], &video_box),
        ("still.jpg", false, &[], b"bytes behind the photo"),
    ];
    for (name, heic, tags, behind) in cases {
        let path = dir.path().join(name);
        if heic {
            let source = picture(dir.path(), "source.png", 640, 480);
            tool("vips", [OsStr::new("copy"), source.as_os_str(), path.as_os_str()]);
        } else {
            std::fs::rename(picture(dir.path(), "picture.jpg", 640, 480), &path).expect("renamed");
        }
        if !tags.is_empty() {
            write_tags(&path, tags);
        }
        let photo = std::fs::read(&path).expect("readable");
        std::fs::write(&path, [&photo, behind].concat()).expect("written");

        let metadata = media.read(&path).await.expect("readable");
        let found = media.find_clip(&path, &metadata.raw).await.expect("readable");

        if name == "still.jpg" {
            assert_eq!(found, None);
            continue;
        }
        let found = found.unwrap_or_else(|| panic!("{name} holds a clip: {:?}", metadata.raw));
        let bytes = std::fs::read(&path).expect("readable");
        let start = usize::try_from(found.offset).expect("small");
        assert_eq!((&bytes[start..start + length], found.length), (&clip[..], length as u64), "{name}");
        let probe = media.probe(&path, Some(found)).await.expect("probes");
        assert_eq!(probe, media.probe(&clip_path, None).await.expect("probes"));
        let transcode = dir.path().join("transcode.mp4");
        media.transcode(&path, Some(found), &probe, &transcode).await.expect("transcodes");
        assert_eq!(media.probe(&transcode, None).await.expect("probes").video_codec, VideoCodec::H264);
    }
}

/// Samsung's trailer with blocks of these types and names.
fn samsung_trailer(blocks: &[([u8; 4], &str)]) -> Vec<u8> {
    let bytes = |number: usize| u32::try_from(number).expect("small").to_le_bytes();
    let written: Vec<Vec<u8>> = blocks
        .iter()
        .map(|(kind, name)| [kind.as_slice(), &bytes(name.len()), name.as_bytes(), name.as_bytes()].concat())
        .collect();
    let mut back: usize = written.iter().map(Vec::len).sum();
    let mut directory = [b"SEFH".as_slice(), &bytes(107), &bytes(blocks.len())].concat();
    for ((kind, _), block) in blocks.iter().zip(&written) {
        directory.extend([kind.as_slice(), &bytes(back), &bytes(block.len())].concat());
        back -= block.len();
    }
    [written.concat(), directory.clone(), bytes(directory.len()).to_vec(), b"SEFT".to_vec()].concat()
}

#[tokio::test]
async fn traits_are_known_by_what_the_file_says() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let selfie = [([0, 0, 0x10, 0x09], "Front_Cam_Selfie_Info"), ([0, 0, 1, 0x0a], "Image_UTC_Data")];
    let panorama = [([0, 0, 0xe0, 0x08], "Panorama_Shot_Info")];
    let samsung = "-IFD0:Make=samsung";
    let cases: [(&str, &str, Vec<u8>, &[Trait]); 9] = [
        ("front.jpg", "-LensModel=iPhone 15 front camera 2.69mm f/1.9", Vec::new(), &[Trait::Selfie]),
        ("sphere.jpg", "-XMP-GPano:ProjectionType=equirectangular", Vec::new(), &[Trait::Panorama]),
        (
            "pixel.jpg",
            "-XMP-GCamera:SpecialTypeID=com.google.android.apps.camera.gallery.specialtype.SpecialType-PANORAMA",
            Vec::new(),
            &[Trait::Panorama],
        ),
        ("merged.jpg", "-XMP-aux:IsMergedPanorama=true", Vec::new(), &[Trait::Panorama]),
        ("shot.png", "-UserComment=Screenshot", Vec::new(), &[Trait::Screenshot]),
        ("galaxy.jpg", samsung, samsung_trailer(&selfie), &[Trait::Selfie]),
        ("sweep.jpg", samsung, samsung_trailer(&panorama), &[Trait::Panorama]),
        ("back.jpg", samsung, samsung_trailer(&selfie[1..]), &[]),
        ("other.jpg", "-IFD0:Make=Other", samsung_trailer(&selfie), &[]),
    ];
    for (name, tags, behind, expected) in cases {
        let path = picture(dir.path(), name, 64, 64);
        write_tags(&path, &[tags]);
        let photo = std::fs::read(&path).expect("readable");
        std::fs::write(&path, [photo, behind].concat()).expect("written");
        let metadata = media.read(&path).await.expect("readable");
        assert_eq!(media.traits(&path, &metadata.raw, Some(name)).await.expect("readable"), expected, "{name}");
    }
}

#[tokio::test]
async fn a_broken_samsung_trailer_says_nothing() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let path = picture(dir.path(), "galaxy.jpg", 64, 64);
    write_tags(&path, &["-IFD0:Make=samsung"]);
    let metadata = media.read(&path).await.expect("readable");
    let photo = std::fs::read(&path).expect("readable");
    let trailer = samsung_trailer(&[([0, 0, 0x10, 0x09], "Front_Cam_Selfie_Info")]);
    let traits = async |behind: &[u8]| {
        std::fs::write(&path, [&photo, behind].concat()).expect("written");
        media.traits(&path, &metadata.raw, None).await.expect("readable")
    };
    assert_eq!(traits(&trailer).await, [Trait::Selfie]);
    for length in 0..trailer.len() {
        assert_eq!(traits(&trailer[..length]).await, [], "cut to {length} bytes");
    }
    // The start of the block, the entries' number, distance and size and the length of the directory.
    let directory = trailer.len() - 8 - 24;
    for at in [0, directory + 8, directory + 16, directory + 20, trailer.len() - 8] {
        for value in [0, 1, u32::MAX] {
            let mut broken = trailer.clone();
            broken[at..at + 4].copy_from_slice(&value.to_le_bytes());
            let valid = at == directory + 8 && value != 0;
            let expected: &[Trait] = if valid { &[Trait::Selfie] } else { &[] };
            assert_eq!(traits(&broken).await, expected, "{value:#x} at {at}");
        }
    }
    std::fs::remove_file(&path).expect("removed");
    assert!(media.traits(&path, &metadata.raw, None).await.is_err(), "a missing file is no photo without traits");
}

#[tokio::test]
async fn missing_tools_are_reported_by_name() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let picture = picture(dir.path(), "picture.jpg", 64, 64);
    let clip = video(dir.path(), "clip.mp4", &["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
    let present = media();
    let metadata = present.read(&picture).await.expect("readable");
    let probe = present.probe(&clip, None).await.expect("probes");

    let nowhere = dir.path().join("nowhere");
    let absent = Media::new(
        Tools { exiftool: nowhere.clone(), vips: nowhere.clone(), ffmpeg: nowhere.clone(), ffprobe: nowhere },
        present.limits(),
        confine(),
        workplaces(),
    );
    let missing = |result: Result<_, Error>| match result {
        Err(Error::ToolMissing { tool, .. }) => Some(tool),
        _ => None,
    };
    assert_eq!(missing(absent.read(&picture).await.map(drop)), Some(Tool::ExifTool));
    assert_eq!(missing(absent.probe(&clip, None).await.map(drop)), Some(Tool::Ffprobe));
    let out = Out::new();
    assert_eq!(missing(absent.render_image(&picture, &metadata, out.renditions()).await.map(drop)), Some(Tool::Vips));
    assert_eq!(missing(absent.render_video(&clip, &probe, out.renditions()).await.map(drop)), Some(Tool::Ffmpeg));
}

#[tokio::test]
async fn the_check_names_the_first_missing_tool() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let nowhere = dir.path().join("nowhere");
    let limits = media().limits();
    assert!(media().check().await.is_ok());
    let missing = |tools: Tools| async move {
        match Media::new(tools, limits, confine(), workplaces()).check().await {
            Err(Error::ToolMissing { tool, .. }) => Some(tool),
            _ => None,
        }
    };
    assert_eq!(missing(Tools { exiftool: nowhere.clone(), ..Tools::default() }).await, Some(Tool::ExifTool));
    assert_eq!(missing(Tools { vips: nowhere.clone(), ..Tools::default() }).await, Some(Tool::Vips));
    assert_eq!(missing(Tools { ffmpeg: nowhere.clone(), ..Tools::default() }).await, Some(Tool::Ffmpeg));
    assert_eq!(missing(Tools { ffprobe: nowhere, ..Tools::default() }).await, Some(Tool::Ffprobe));
}
