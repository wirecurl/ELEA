//! Parts of videos, made with the real ffmpeg and ffprobe of videos the tests make themselves.

use std::ffi::OsStr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use elea_media::{
    CaptureTimeSource, Confine, CopyFormat, Cut, Error, Limits, Media, Recorded, Tool, Tools, VideoFacts, Workplaces,
};
use jiff::civil::date;
use jiff::tz::Offset;

mod script;

fn media_with(tools: Tools) -> Media {
    let confine = Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs");
    let workplaces = Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() };
    Media::new(tools, Limits::for_resources(None, NonZeroUsize::MIN.saturating_add(1)), confine, workplaces)
}

fn media() -> Media {
    media_with(Tools::default())
}

fn output<S: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = S>) -> String {
    let output = Command::new(program).args(args).output().expect("the tool is installed");
    assert!(output.status.success(), "{program} failed: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).expect("UTF-8")
}

const SECONDS: &str = "8";
const H264: &[&str] = &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"];
/// Key frames a second apart, with frames between them that are made from later ones.
const CLOSED: &[&str] = &["-x264-params", "keyint=30:min-keyint=30:scenecut=0:bframes=3:b-adapt=0", "-c:a", "aac"];
/// The same as phones by Apple record it: frames stored after a key frame show before it and need others from before it.
const OPEN: &[&str] = &[
    "-c:v",
    "libx265",
    "-preset",
    "ultrafast",
    "-x265-params",
    "log-level=error:open-gop=1:keyint=30:min-keyint=30:scenecut=0:bframes=3:b-adapt=0",
    "-tag:v",
    "hvc1",
    "-c:a",
    "aac",
];

fn video(dir: &Path, name: &str, options: &[&[&str]]) -> PathBuf {
    let path = dir.join(name);
    let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30"];
    args.extend(["-f", "lavfi", "-i", "sine=frequency=440", "-t", SECONDS]);
    args.extend(options.iter().copied().flatten());
    output("ffmpeg", args.iter().map(OsStr::new).chain([path.as_os_str()]));
    path
}

fn cut(start: u64, end: u64) -> Cut {
    Cut { start: Duration::from_millis(start), end: Duration::from_millis(end) }
}

/// The hash of every frame, or of every packet of sound decoded, those an edit list hides included if asked for.
fn decoded(path: &Path, stream: &str, with_hidden: bool) -> Vec<String> {
    let mut args = vec!["-v", "error"];
    if with_hidden {
        args.extend(["-ignore_editlist", "1"]);
    }
    let args = args.into_iter().map(OsStr::new).chain([OsStr::new("-i"), path.as_os_str()]);
    let rest = ["-map", stream, "-fps_mode", "passthrough", "-f", "framemd5", "-"];
    let text = output("ffmpeg", args.chain(rest.iter().map(OsStr::new)));
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.rsplit(',').next().expect("a hash").trim().to_owned())
        .collect()
}

fn listed(path: &Path, entries: &str) -> String {
    let args = ["-v", "error", "-show_entries", entries, "-of", "compact=p=0"];
    output("ffprobe", args.iter().map(OsStr::new).chain([path.as_os_str()]))
}

async fn copied(source: &Path, cut: Cut, destination: &Path) -> bool {
    let media = media();
    let probe = media.probe(source, None).await.expect("probed");
    let made = media.copy_video(source, &probe, Some(cut), VideoFacts::default(), destination).await;
    made.expect("copied or not").is_some()
}

#[tokio::test]
async fn a_copy_holds_the_very_frames_from_the_next_key_frame_to_the_end_and_no_others() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let opened = dir.path().join("opened.mp4");
    let pcm: &[&str] = &["-c:a", "pcm_s16le"];
    for (name, options) in [
        ("closed.mp4", [H264, CLOSED].as_slice()),
        ("open.mov", &[OPEN]),
        ("sound.mov", &[H264, CLOSED, pcm]),
        ("silent.mp4", &[H264, CLOSED, &["-an"]]),
    ] {
        let source = video(dir.path(), name, options);
        let frames = decoded(&source, "0:V:0", false);
        for (chosen, first, most) in [
            (cut(1510, 6810), 60, 205),
            (cut(2000, 7000), 60, 210),
            (cut(1950, 6900), 60, 207),
            // Up to the end, and from the beginning.
            (cut(3000, 8000), 90, 240),
            (cut(0, 5000), 0, 150),
        ] {
            assert!(copied(&source, chosen, &opened).await, "{name}: {chosen:?}");
            let kept = decoded(&opened, "0:V:0", true);
            let last = first + kept.len();
            // The last few may need one from beyond the end.
            assert!((most - 4..=most).contains(&last), "{name}: {chosen:?} up to {last}");
            assert_eq!(kept, frames[first..last], "{name}: {chosen:?}");
            assert_eq!(kept, decoded(&opened, "0:V:0", false), "{name}: nothing is hidden");
            if name != "silent.mp4" {
                let heard = decoded(&opened, "0:a:0", true).len();
                assert!(heard > 1, "{name}: {heard}");
            }
        }
    }
}

#[tokio::test]
async fn sound_from_before_and_after_the_part_is_not_in_the_copy() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = dir.path().join("source.mov");
    // Loud before 2.0 s and after 5.0 s, silent between.
    let sound = "sine=frequency=440,volume=enable='between(t,2,5)':volume=0";
    let mut args =
        vec!["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-f", "lavfi", "-i", sound];
    args.extend(["-t", SECONDS]);
    args.extend(H264.iter().chain(CLOSED).chain(&["-c:a", "pcm_s16le"]));
    output("ffmpeg", args.iter().map(OsStr::new).chain([source.as_os_str()]));
    let copy = dir.path().join("copy.mov");
    assert!(copied(&source, cut(1500, 5000), &copy).await);
    let args = ["-v", "error", "-ignore_editlist", "1", "-i"].iter().map(OsStr::new).chain([copy.as_os_str()]);
    let rest = ["-map", "0:a:0", "-f", "s16le", "-c:a", "pcm_s16le", "-"];
    let samples =
        Command::new("ffmpeg").args(args.chain(rest.iter().map(OsStr::new))).output().expect("decoded").stdout;
    assert!(samples.len() > 200_000, "{}", samples.len());
    assert!(samples.iter().all(|byte| *byte == 0));
}

#[tokio::test]
async fn a_copy_tells_when_it_was_recorded_and_nothing_else() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let subtitles = dir.path().join("words.srt");
    std::fs::write(&subtitles, "1\n00:00:00,000 --> 00:00:08,000\nN 47.3 E 8.5\n").expect("written");
    let recorded = dir.path().join("recorded.mov");
    let mut args = vec!["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30"];
    args.extend(["-f", "lavfi", "-i", "sine=frequency=440", "-i"]);
    let maps = ["-map", "0", "-map", "1", "-map", "1", "-map", "2", "-c:s", "mov_text", "-t", SECONDS];
    let tags = [
        "-movflags",
        "use_metadata_tags",
        "-metadata",
        "com.apple.quicktime.location.ISO6709=+47.3000+008.5000+400/",
        "-metadata",
        "com.apple.quicktime.model=iPhone",
        "-metadata",
        "com.apple.quicktime.creationdate=2020-01-01T00:00:00+0000",
        "-metadata:s:v:0",
        "handler_name=Somebody",
    ];
    let words = args.iter().map(OsStr::new).chain([subtitles.as_os_str()]);
    output(
        "ffmpeg",
        words.chain(maps.iter().chain(&tags).chain(H264).chain(CLOSED).map(OsStr::new)).chain([recorded.as_os_str()]),
    );
    let rotated = dir.path().join("rotated.mov");
    let args = ["-v", "error", "-display_rotation", "90", "-i"].iter().map(OsStr::new).chain([recorded.as_os_str()]);
    let rest = ["-map", "0", "-c", "copy", "-movflags", "use_metadata_tags"];
    output("ffmpeg", args.chain(rest.iter().map(OsStr::new)).chain([rotated.as_os_str()]));
    assert!(listed(&rotated, "format_tags").contains("+47.3000"), "the original tells the place");

    let media = media();
    let probe = media.probe(&rotated, None).await.expect("probed");
    assert_eq!(probe.copy_format(), CopyFormat::Mp4);
    let copy = dir.path().join("copy.mp4");
    let local = date(2024, 1, 24).at(15, 50, 14, 0);
    let when = Recorded { local, offset: Offset::from_seconds(3600).ok() };
    let facts = VideoFacts { recorded: Some(when), position: None };
    let made = media.copy_video(&rotated, &probe, Some(cut(1000, 6000)), facts, &copy).await.expect("copied");
    assert_eq!(made, Some(CopyFormat::Mp4));

    assert_eq!(
        // Older versions of ffprobe end a line with a bar where more could follow.
        listed(&copy, "stream=codec_type").lines().map(|line| line.trim_end_matches('|')).collect::<Vec<_>>(),
        ["codec_type=video", "codec_type=audio"]
    );
    let tags = listed(&copy, "format_tags:stream_tags");
    let mut known: Vec<&str> = tags
        .split(['|', '\n'])
        .filter_map(|tag| tag.strip_prefix("tag:")?.split_once('=').map(|(name, _)| name))
        .collect();
    known.sort_unstable();
    known.dedup();
    let harmless = [
        "com.apple.quicktime.creationdate",
        "compatible_brands",
        "creation_time",
        "encoder",
        "handler_name",
        "language",
        "major_brand",
        "minor_version",
        "vendor_id",
    ];
    assert!(known.iter().all(|name| harmless.contains(name)), "{tags}");
    assert!(!tags.contains("Somebody") && !tags.contains("2020"), "{tags}");
    let bytes = std::fs::read(&copy).expect("readable");
    for secret in ["+47.3", "iPhone", "Somebody"] {
        assert!(!bytes.windows(secret.len()).any(|window| window == secret.as_bytes()), "{secret}");
    }
    let read = media.read(&copy).await.expect("read").parsed;
    let time = read.capture_time.expect("a time");
    assert_eq!((time.local, time.offset, time.source), (local, when.offset, CaptureTimeSource::Offset));
    assert_eq!(media.probe(&copy, None).await.expect("probed").rotation, probe.rotation);
}

#[tokio::test]
async fn a_part_that_cannot_be_copied_leaves_no_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let copy = dir.path().join("copy.mp4");
    let sparse = video(dir.path(), "sparse.mp4", &[H264, &["-g", "300", "-c:a", "aac"]]);
    let matroska = video(dir.path(), "other.mkv", &[H264, CLOSED]);
    let common = video(dir.path(), "common.mp4", &[H264, CLOSED]);
    let strange = video(dir.path(), "strange.mp4", &[&["-c:v", "mpeg4", "-g", "30"]]);
    let whole = cut(1000, 7000);
    for (source, chosen) in [(&sparse, whole), (&matroska, whole), (&strange, whole), (&common, cut(1100, 2100))] {
        let probe = media.probe(source, None).await.expect("probed");
        assert_eq!(media.copy_delay(source, &probe, chosen).await.expect("looked at"), None, "{chosen:?}");
        assert!(!copied(source, chosen, &copy).await);
        assert!(!copy.exists());
    }
    let probe = media.probe(&common, None).await.expect("probed");
    let delay = media.copy_delay(&common, &probe, cut(1100, 7000)).await.expect("looked at");
    assert_eq!(delay, Some(Duration::from_millis(900)));
}

#[tokio::test]
async fn a_copy_that_holds_more_than_the_part_is_not_kept() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = video(dir.path(), "source.mp4", &[H264, CLOSED]);
    // An ffmpeg that ignores what it should drop.
    let program = dir.path().join("ffmpeg");
    script::write(
        &program,
        "for arg do shift; case $arg in noise=*) arg=null;; esac; set -- \"$@\" \"$arg\"; done; exec ffmpeg \"$@\"",
    );
    let media = media_with(Tools { ffmpeg: program, ..Tools::default() });
    let probe = media.probe(&source, None).await.expect("probed");
    let copy = dir.path().join("copy.mp4");
    let result = media.copy_video(&source, &probe, Some(cut(1500, 6000)), VideoFacts::default(), &copy).await;
    assert!(matches!(result, Err(Error::Output { tool: Tool::Ffmpeg, .. })), "{result:?}");
    assert!(!copy.exists());
}

#[tokio::test]
async fn a_trimmed_light_version_is_exact_and_holds_nothing_else() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = dir.path().join("source.mp4");
    // Black but for 2.5 s to 4.5 s.
    let mut args = vec!["-v", "error", "-f", "lavfi", "-i"];
    args.extend(["color=black:size=320x180:rate=30,drawbox=color=white:t=fill:enable='between(t,2.499,4.49)'"]);
    args.extend(["-f", "lavfi", "-i", "sine=frequency=440", "-t", SECONDS]);
    args.extend(H264.iter().chain(CLOSED));
    output("ffmpeg", args.iter().map(OsStr::new).chain([source.as_os_str()]));
    let media = media();
    let probe = media.probe(&source, None).await.expect("probed");
    let trimmed = dir.path().join("trimmed.mp4");
    media.trim(&source, &probe, cut(2500, 4500), &trimmed).await.expect("trimmed");
    let args = ["-v", "error", "-ignore_editlist", "1", "-i"].iter().map(OsStr::new).chain([trimmed.as_os_str()]);
    let rest = ["-map", "0:V:0", "-vf", "scale=1:1,format=gray", "-fps_mode", "passthrough", "-f", "rawvideo", "-"];
    let frames = Command::new("ffmpeg").args(args.chain(rest.iter().map(OsStr::new))).output().expect("decoded").stdout;
    assert_eq!(frames.len(), 60);
    assert!(frames.iter().all(|brightness| *brightness > 200), "{frames:?}");
    let made = media.probe(&trimmed, None).await.expect("probed");
    assert!(made.is_light());
    assert!(made.duration.is_some_and(|length| length.abs_diff(Duration::from_secs(2)) < Duration::from_millis(50)));
}
