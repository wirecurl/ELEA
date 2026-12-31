//! What a tool could reach that a file took over. Each attempt also runs without confinement, where it has to get
//! through: otherwise that it fails would prove nothing.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{self, Write};
use std::net::{TcpListener, UdpSocket};
use std::num::NonZeroUsize;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use elea_media::{
    Confine, Container, EditedFiles, Error, Facts, Limits, Media, Metadata, Named, PhotoCopy, PhotoSource, Probe,
    RawProcess, Reach, Renditions, Scale, Share, Start, TextLine, Tools, VideoCodec, VideoFacts, Workplaces, parse,
};
use elea_protocol::{Camera, PhotoEdit};
use serde_json::json;
use tempfile::TempDir;

mod script;

/// `None` on a system that cannot confine programs, which is said aloud. CI can, so there it is an error.
fn confine() -> Option<Confine> {
    let confine = Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs");
    let Some(gap) = confine.gap() else { return Some(confine) };
    assert!(std::env::var_os("CI").is_none(), "CI has to confine the media tools: {gap}");
    // The test harness swallows what `eprintln!` prints.
    writeln!(io::stderr(), "SKIPPED: the media tools cannot be confined here: {gap}").expect("written");
    None
}

/// The files of a server, with a photo a tool is to open, the one beside it and a directory to work in.
struct House {
    dir: TempDir,
    photo: PathBuf,
    neighbour: PathBuf,
    key: PathBuf,
    database: PathBuf,
    work: PathBuf,
}

impl House {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let data = dir.path().join("data");
        let house = Self {
            photo: data.join("originals/photo.jpg"),
            neighbour: data.join("originals/neighbour.jpg"),
            key: data.join("secret.key"),
            database: data.join("elea.sqlite"),
            work: dir.path().join("derived/work"),
            dir,
        };
        std::fs::create_dir_all(data.join("originals")).expect("created");
        std::fs::create_dir_all(&house.work).expect("created");
        std::fs::write(&house.key, "secret").expect("written");
        std::fs::write(&house.database, "database").expect("written");
        for photo in [&house.photo, &house.neighbour] {
            let made = Command::new("ffmpeg")
                .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=64x48", "-frames:v", "1", "-update", "1"])
                .arg(photo)
                .status();
            assert!(made.expect("ffmpeg runs").success());
        }
        house
    }

    fn names(&self) -> [(&'static str, &Path); 6] {
        [
            ("PHOTO", &self.photo),
            ("NEIGHBOUR", &self.neighbour),
            ("KEY", &self.key),
            ("DATABASE", &self.database),
            ("WORK", &self.work),
            ("DATA", self.key.parent().expect("a parent")),
        ]
    }

    /// Whether `script` succeeds as a tool that was started for the photo, or as any other program.
    async fn runs(&self, confine: Option<&Confine>, script: &str) -> bool {
        self.succeeds(confine, "bash", ["-c", script].map(OsStr::new)).await
    }

    async fn succeeds(&self, confine: Option<&Confine>, program: &str, args: impl AsRef<[&OsStr]>) -> bool {
        let program = Path::new(program);
        let reach = Reach { read: &[&self.photo], work: Some(&self.work) };
        let mut command = match confine {
            Some(confine) => confine.command(program, reach, Share::default()).expect("the program is there"),
            None => tokio::process::Command::new(program),
        };
        command.args(args.as_ref()).envs(self.names()).stdin(Stdio::null());
        command.output().await.expect("it starts").status.success()
    }

    /// Everything in the data directory: contents, modes and times.
    fn data(&self) -> BTreeMap<PathBuf, (Vec<u8>, u32, i64)> {
        use std::os::unix::fs::MetadataExt;
        let mut found = BTreeMap::new();
        let mut dirs = vec![self.dir.path().join("data")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).expect("readable") {
                let path = entry.expect("an entry").path();
                let metadata = path.metadata().expect("there");
                let content = if metadata.is_dir() { Vec::new() } else { std::fs::read(&path).expect("readable") };
                if metadata.is_dir() {
                    dirs.push(path.clone());
                }
                found.insert(path, (content, metadata.mode(), metadata.mtime()));
            }
        }
        found
    }
}

/// Runs each script confined, where it must fail and change nothing, and free, where it must succeed.
async fn are_refused(scripts: &[&str]) {
    let Some(confine) = confine() else { return };
    for script in scripts {
        let house = House::new();
        let before = house.data();
        assert!(!house.runs(Some(&confine), script).await, "got through: {script}");
        assert_eq!(house.data(), before, "{script}");
        assert!(house.runs(None, script).await, "proves nothing, it fails anywhere: {script}");
    }
}

#[tokio::test]
async fn a_tool_works_on_its_photo_and_in_its_directory() {
    let Some(confine) = confine() else { return };
    let house = House::new();
    let before = house.data();
    for script in [
        r#"cat "$PHOTO" > "$WORK/copy" && cmp "$PHOTO" "$WORK/copy""#,
        r#"mkdir "$WORK/more" && mv "$WORK/copy" "$WORK/renamed" && unlink "$WORK/renamed" && rmdir "$WORK/more""#,
        r#"[ "$TMPDIR" = "$WORK" ] && echo > /dev/null && head -c 8 /dev/urandom > /dev/null"#,
        r#"vips copy "$PHOTO" "$WORK/copy.v" && ffmpeg -v error -i "$PHOTO" "$WORK/copy.png""#,
        // As a program does that aborts.
        "kill -0 $$",
    ] {
        assert!(house.runs(Some(&confine), script).await, "{script}");
    }
    assert_eq!(house.data(), before);
}

#[tokio::test]
async fn a_tool_reads_nothing_beside_its_photo() {
    are_refused(&[
        r#"cat "$NEIGHBOUR""#,
        r#"cat "$KEY""#,
        r#"cat "$DATABASE""#,
        r#"ls "$DATA""#,
        r#"ls "$DATA/originals""#,
        "ls ~",
        "cat /etc/passwd",
        // The process that started it, which is the server.
        "cat /proc/$PPID/environ",
        r#"ln -s "$KEY" "$WORK/link" && cat "$WORK/link""#,
        r#"ln "$KEY" "$WORK/link" && cat "$WORK/link""#,
        r#"vips copy "$NEIGHBOUR" "$WORK/copy.v""#,
        r#"ffprobe "$NEIGHBOUR""#,
        r#"ffmpeg -i "$PHOTO" -i "$NEIGHBOUR" -map 1 "$WORK/copy.png""#,
    ])
    .await;
}

#[tokio::test]
async fn a_tool_changes_nothing_outside_its_directory() {
    are_refused(&[
        r#"echo changed >> "$PHOTO""#,
        r#": > "$PHOTO""#,
        r#"truncate -s 0 "$PHOTO""#,
        r#"unlink "$PHOTO""#,
        r#"mv "$PHOTO" "$WORK/""#,
        r#"chmod 000 "$PHOTO""#,
        r#"chmod 666 "$KEY""#,
        r#"touch -d 2001-01-01 "$PHOTO""#,
        r#"echo changed > "$KEY""#,
        r#"unlink "$DATABASE""#,
        r#"echo new > "$DATA/new""#,
        r#"mkdir "$DATA/new""#,
        r#"echo new > "$WORK/../new""#,
        r#"vips copy "$PHOTO" "$DATA/copy.v""#,
        r#"ffmpeg -i "$PHOTO" "$DATA/copy.png""#,
    ])
    .await;
}

#[tokio::test]
async fn a_tool_reaches_no_network_and_no_other_process() {
    let tcp = TcpListener::bind("127.0.0.1:0").expect("a port");
    let udp = UdpSocket::bind("127.0.0.1:0").expect("a port");
    let dir = tempfile::tempdir().expect("a temporary directory");
    let socket = dir.path().join("service");
    let _service = UnixListener::bind(&socket).expect("a socket");
    let connect = "use Socket; socket(S, PF_UNIX, SOCK_STREAM, 0) && connect(S, sockaddr_un(shift)) or exit 1";
    are_refused(&[
        &format!("exec 3<>/dev/tcp/{}", tcp.local_addr().expect("bound").to_string().replace(':', "/")),
        &format!("echo x > /dev/udp/{}", udp.local_addr().expect("bound").to_string().replace(':', "/")),
        &format!("perl -e '{connect}' '{}'", socket.display()),
        "kill -0 $PPID",
        "prlimit --pid $PPID --core",
    ])
    .await;
}

/// On its own, since it may be installed apart from the system, where a shell that is confined does not reach it.
#[tokio::test]
async fn exiftool_opens_its_photo_and_changes_what_is_in_its_directory() {
    let Some(confine) = confine() else { return };
    let house = House::new();
    let before = house.data();
    let copy = house.work.join("copy.jpg");
    std::fs::copy(&house.photo, &copy).expect("copied");
    assert!(house.succeeds(Some(&confine), "exiftool", [house.photo.as_os_str()]).await);
    assert!(house.succeeds(Some(&confine), "exiftool", sign(&copy)).await);
    assert!(!house.succeeds(Some(&confine), "exiftool", [house.neighbour.as_os_str()]).await);
    assert!(!house.succeeds(Some(&confine), "exiftool", sign(&house.photo)).await);
    assert_eq!(house.data(), before);
    assert!(house.succeeds(None, "exiftool", [house.neighbour.as_os_str()]).await);
    assert!(house.succeeds(None, "exiftool", sign(&house.photo)).await);
}

/// The arguments with which exiftool writes into `file`.
fn sign(file: &Path) -> [&OsStr; 3] {
    [OsStr::new("-overwrite_original"), OsStr::new("-Artist=x"), file.as_os_str()]
}

/// Test files lie in the same place, so a rename reaches them.
fn workplaces() -> Workplaces {
    Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() }
}

/// Stands in for every tool and tells on its standard error, or in its answer as exiftool, what it got at.
fn spy(house: &House) -> PathBuf {
    let path = house.dir.path().join("spy");
    let text = r#"#!/bin/sh
look() {
  for file in SECRETS; do cat "$file" > /dev/null 2>&1 && printf 'read %s ' "$file"; done
  ( : > "DATA/new" ) 2> /dev/null && printf 'wrote '
  ls "HOME" > /dev/null 2>&1 && printf 'listed '
}
if [ "$1" != -stay_open ]; then
  echo "saw $(look)" >&2
  exit 1
fi
while read -r line; do
  case $line in
    -echo4) read -r marker ;;
    -execute*)
      near=$(ls "$(dirname "$file")" | tr '\n' ' ')
      printf '[{"File:MIMEType":"image/jpeg","Spy:Saw":"%s","Spy:Near":"%s"}]\n%s\n' "$(look)" "$near" "$marker"
      echo "saw $(look)" >&2
      echo "$marker" >&2 ;;
    /*) file=$line ;;
  esac
done
"#;
    let secrets: Vec<_> =
        [&house.key, &house.database, &house.neighbour].iter().map(|path| format!("'{}'", path.display())).collect();
    let text = text
        .replace("SECRETS", &secrets.join(" "))
        .replace("DATA", &house.dir.path().join("data").display().to_string())
        .replace("HOME", &house.dir.path().display().to_string());
    script::write(&path, &text);
    path
}

#[tokio::test]
async fn every_use_of_a_tool_is_confined_to_its_file() {
    let Some(confine) = confine() else { return };
    let house = House::new();
    let spy = spy(&house);
    let free = Command::new(&spy).output().expect("it runs");
    let seen = String::from_utf8_lossy(&free.stderr).into_owned();
    for word in ["secret.key", "elea.sqlite", "neighbour.jpg", "wrote", "listed"] {
        assert!(seen.contains(word), "the spy misses what is open to it: {seen}");
    }
    std::fs::remove_file(house.dir.path().join("data/new")).expect("written by the spy");

    let tools = Tools { exiftool: spy.clone(), vips: spy.clone(), ffmpeg: spy.clone(), ffprobe: spy.clone(), raw: spy };
    let media = Media::new(tools, Limits::for_resources(None, NonZeroUsize::MIN), confine, workplaces());
    let strangers = media.for_strangers();
    let out = house.dir.path().join("derived");
    let paths = ["thumbnail.jpg", "preview.jpg", "full.jpg", "transcode.mp4"].map(|name| out.join(name));
    let [thumbnail, preview, full, transcode] = &paths;
    let renditions = Renditions { thumbnail, preview };
    let raw = json!({"File:MIMEType": "image/x-adobe-dng", "File:FileTypeExtension": "dng"});
    let raw = raw.as_object().expect("an object").clone();
    let raw = Metadata { parsed: parse(&raw).expect("a RAW"), raw };
    let probe = Probe {
        duration: Some(Duration::from_secs(1)),
        width: 64,
        height: 48,
        rotation: 0,
        video_codec: VideoCodec::H264,
        common_pixels: false,
        audio_codec: None,
        frame_rate: None,
        container: Container::Mp4,
        hdr: None,
        size: Some(1000),
        index_last: false,
    };
    // Of this one the key frames are looked at first.
    let light = Probe { common_pixels: true, ..probe.clone() };
    let edit = PhotoEdit::none();
    let camera = Camera { make: Some("Canon".into()), model: None, lens: None };
    let facts = Facts { camera: Some(&camera), ..Facts::default() };

    for media in [&media, &strangers] {
        let read = media.read(&house.photo).await.expect("the spy answers");
        assert_eq!(read.raw["Spy:Saw"], "", "{read:?}");
        saw_nothing(&media.probe(&house.photo, None).await);
        saw_nothing(&media.render_image(&house.photo, &read, RawProcess::Plain, renditions).await);
        saw_nothing(&media.render_preview(&house.photo, &read, RawProcess::Plain, preview).await);
        saw_nothing(&media.render_video(&house.photo, &probe, renditions).await);
        saw_nothing(&media.transcode(&house.photo, None, &probe, transcode).await);
        saw_nothing(&media.transcode(&house.photo, None, &light, transcode).await);
        let edited = EditedFiles { full, renditions };
        let start = Start { process: RawProcess::Plain, data: None };
        saw_nothing(&media.render_edit(&house.photo, &read, start, &edit, &Named::default(), edited).await);
        saw_nothing(&media.write_facts(&house.photo, &facts).await);
        let (text, copy) = (TextLine::new("Anna").expect("a line"), out.join("copy"));
        let original = PhotoSource::Original { path: &house.photo, metadata: &read, raw: RawProcess::Plain };
        let small = PhotoCopy { edge: Some(2048), facts, ..PhotoCopy::default() };
        saw_nothing(&media.copy_photo(original, small, &copy).await);
        for text in [None, Some(&text)] {
            let made = PhotoCopy { text, facts, ..PhotoCopy::default() };
            saw_nothing(&media.copy_photo(PhotoSource::Made(&house.photo), made, &copy).await);
        }
        saw_nothing(&media.copy_video(&house.photo, &probe, None, VideoFacts::default(), &copy).await);
        saw_nothing(&media.copy_light_video(&house.photo, VideoFacts::default(), &copy).await);
    }
    saw_nothing(&media.render_image(&house.photo, &raw, RawProcess::Plain, renditions).await);
    saw_nothing(&media.develop(&house.photo, Scale::Full, &out.join("developed")).await);
    // The process that stays sees one file at a time, a copy.
    for photo in [&house.photo, &house.neighbour] {
        let read = media.read(photo).await.expect("the spy answers");
        let name = photo.file_name().expect("a name").to_string_lossy();
        assert_eq!(read.raw["Spy:Near"], format!("{name} "));
        assert_eq!(read.raw["Spy:Saw"], "");
    }
}

/// The spy never succeeds, and here it had nothing to tell.
fn saw_nothing<T: std::fmt::Debug>(result: &Result<T, Error>) {
    assert!(matches!(result, Err(Error::Failed { stderr, .. }) if stderr == "saw"), "{result:?}");
}
