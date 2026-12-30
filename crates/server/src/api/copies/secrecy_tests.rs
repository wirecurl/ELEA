//! What the bytes of finished copies tell, whatever kind of file they were made from.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use axum::http::StatusCode;
use elea_protocol::ResourceRole;
use serde_json::{Map, Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use super::tests::{Running, done, get, ordered, run_jobs};
use crate::api::commands::edit_tests::{applied, set, turned};
use crate::api::commands::trim_tests::trim;
use crate::storage::Storage;
use crate::testing::{Session, TestApp, fixtures};

const PLACE: &str = "Winterthur";
/// 47° 29.994' N, 8° 43.47' E, in an offset that no other number is taken for.
const COORDINATES: [&str; 5] = ["47.4999", "8.7245", "47,29.99", "8,43.47", "47 29.99"];
const OFFSETS: [&str; 2] = ["+05:30", "+0530"];
/// Degrees and minutes as EXIF has them: two fractions.
const DEGREES: [[u32; 4]; 2] = [[47, 1, 29, 1], [8, 1, 43, 1]];

/// Every tag a copy may have beside those of the file system, whatever exiftool finds. What a copy has more than these
/// has to be thought about.
pub(in crate::api) const PHOTO_TAGS: &[&str] = &[
    "ExifIFD:ColorSpace",
    "ExifIFD:ComponentsConfiguration",
    "ExifIFD:DateTimeOriginal",
    "ExifIFD:ExifVersion",
    "ExifIFD:FlashpixVersion",
    "File:BitsPerSample",
    "File:ColorComponents",
    "File:EncodingProcess",
    "File:ExifByteOrder",
    "File:FileType",
    "File:FileTypeExtension",
    "File:ImageHeight",
    "File:ImageWidth",
    "File:MIMEType",
    "File:YCbCrSubSampling",
    "IFD0:Artist",
    "IFD0:Copyright",
    "IFD0:ResolutionUnit",
    "IFD0:XResolution",
    "IFD0:YCbCrPositioning",
    "IFD0:YResolution",
    "JFIF:JFIFVersion",
    "JFIF:ResolutionUnit",
    "JFIF:XResolution",
    "JFIF:YResolution",
];

/// The same for videos, whose container also has [`numbers`](Found::beside) for each track.
pub(in crate::api) const VIDEO_TAGS: &[&str] = &[
    "File:FileType",
    "File:FileTypeExtension",
    "File:MIMEType",
    "Keys:CreationDate",
    "Keys:CreationTime",
    "Keys:Encoder",
    "QuickTime:CompatibleBrands",
    "QuickTime:CreateDate",
    "QuickTime:Free",
    "QuickTime:HandlerType",
    "QuickTime:MajorBrand",
    "QuickTime:MatrixStructure",
    "QuickTime:MediaData",
    "QuickTime:MinorVersion",
    "QuickTime:ModifyDate",
    "Track:AVCConfiguration",
    "Track:AudioFormat",
    "Track:ChunkOffset",
    "Track:ColorProfiles",
    "Track:CompositionTimeToSample",
    "Track:CompressorID",
    "Track:HEVCConfiguration",
    "Track:HandlerType",
    "Track:IdependentAndDisposableSamples",
    "Track:MatrixStructure",
    "Track:MediaCreateDate",
    "Track:MediaLanguageCode",
    "Track:MediaModifyDate",
    "Track:OpColor",
    "Track:PixelAspectRatio",
    "Track:SampleGroupDescription",
    "Track:SampleSizes",
    "Track:SampleToChunk",
    "Track:SampleToGroup",
    "Track:SyncSampleTable",
    "Track:TimeToSampleTable",
    "Track:TrackCreateDate",
    "Track:TrackModifyDate",
    "Track:Unknown_btrt",
    "Track:Unknown_edts",
    "Track:Unknown_esds",
    "Track:Unknown_free",
    "Track:Unknown_hvcC",
    "Track:VideoFieldOrder",
];

pub(in crate::api) struct Found {
    /// The words and numbers that must not be there.
    pub secrets: Vec<String>,
    pub tags: Map<String, Value>,
}

/// The words and numbers of `bytes` that tell of the place or the offset.
pub(in crate::api) fn secrets(bytes: &[u8]) -> Vec<String> {
    let has = |wanted: &[u8]| bytes.windows(wanted.len()).any(|window| window == wanted);
    let mut secrets = Vec::new();
    for word in COORDINATES.into_iter().chain(OFFSETS).chain([PLACE]) {
        let wide = |bytes: fn(u16) -> [u8; 2]| word.encode_utf16().flat_map(bytes).collect::<Vec<_>>();
        if has(word.as_bytes()) || has(&wide(u16::to_le_bytes)) || has(&wide(u16::to_be_bytes)) {
            secrets.push(word.to_owned());
        }
    }
    for degrees in DEGREES {
        if has(&degrees.map(u32::to_le_bytes).concat()) || has(&degrees.map(u32::to_be_bytes).concat()) {
            secrets.push(format!("{degrees:?}"));
        }
    }
    secrets
}

pub(in crate::api) fn look(path: &Path) -> Found {
    let secrets = secrets(&std::fs::read(path).expect("the file"));
    let args = ["-ee", "-a", "-u", "-G1", "-n", "-j", "-x", "System:all", "-x", "ExifTool:all", "-x", "Composite:all"];
    let output = Command::new("exiftool").args(args).arg(path).output().expect("exiftool runs");
    let mut read: Vec<Map<String, Value>> = serde_json::from_slice(&output.stdout).expect("JSON");
    let mut tags = read.remove(0);
    tags.remove("SourceFile");
    Found { secrets, tags }
}

impl Found {
    /// What is there beside the `allowed`. The tables of a container are full of numbers, and other versions of ffmpeg
    /// write others: those may be there, as long as they are of the two tracks of a copy or of the whole.
    pub fn beside(&self, allowed: &[&str]) -> BTreeMap<&str, &Value> {
        let is_allowed = |name: &str, value: &Value| {
            let (group, tag) = name.split_once(':').expect("a group");
            let is_track = ["Track1", "Track2"].contains(&group);
            // What ffmpeg calls every track.
            let is_plain = tag == "HandlerDescription" && (value == "VideoHandler" || value == "SoundHandler");
            allowed.contains(&name)
                || is_track && (is_plain || allowed.contains(&format!("Track:{tag}").as_str()))
                || (is_track || group == "QuickTime") && value.is_number() && !tag.starts_with("GPS")
                // A colour profile says how to show the colours, not which picture it is.
                || group.starts_with("ICC")
        };
        let tags = self.tags.iter().map(|(name, value)| (name.as_str(), value));
        tags.filter(|(name, value)| !is_allowed(name, value)).collect()
    }
}

/// Tells of the place in every way a photo can.
fn tag(photo: &Path) {
    fixtures::tag(
        photo,
        &[
            "-n",
            "-EXIF:GPSLatitude=47.4999",
            "-EXIF:GPSLatitudeRef=N",
            "-EXIF:GPSLongitude=8.7245",
            "-EXIF:GPSLongitudeRef=E",
            "-XMP-exif:GPSLatitude=47.4999",
            "-XMP-exif:GPSLongitude=8.7245",
            "-EXIF:DateTimeOriginal=2024:07:01 12:30:05",
            "-EXIF:OffsetTimeOriginal=+05:30",
            "-XMP-photoshop:City=Winterthur",
            "-XMP-dc:Title=Winterthur",
            "-EXIF:ImageDescription=Winterthur",
            "-EXIF:UserComment=Winterthur",
            "-EXIF:Make=Secret",
            "-EXIF:LensModel=Secret",
            "-EXIF:Artist=Anna",
            "-EXIF:Copyright=Anna 2024",
        ],
    );
}

/// A video that tells of the place in its container, among its pictures as camcorders do, and in a track of its own as
/// drones do.
pub(in crate::api) fn film(dir: &Path, name: &str, codec: &[&str]) -> PathBuf {
    let (path, track) = (dir.join(name), dir.join("track.srt"));
    std::fs::write(&track, "1\n00:00:00,000 --> 00:00:03,000\nGPS(47.4999,8.7245) Winterthur\n").expect("written");
    let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25"];
    args.extend(["-f", "lavfi", "-i", "sine=frequency=440", "-i"]);
    let after = [
        ["-map", "0:v"],
        ["-map", "1:a"],
        ["-map", "2:s"],
        ["-t", "4"],
        ["-g", "25"],
        ["-pix_fmt", "yuv420p"],
        ["-c:a", "aac"],
        ["-c:s", "mov_text"],
        ["-metadata", "com.apple.quicktime.location.ISO6709=+47.4999+008.7245/"],
        ["-metadata", "com.apple.quicktime.creationdate=2024-07-01T12:30:05+0530"],
        ["-metadata", "title=Winterthur"],
        ["-metadata", "make=Secret"],
        ["-metadata:s:v:0", "handler_name=Winterthur"],
        ["-metadata:s:a:0", "handler_name=Winterthur"],
        ["-movflags", "use_metadata_tags"],
    ];
    let made = Command::new("ffmpeg")
        .args(args)
        .arg(&track)
        .args(after.iter().flatten().chain(codec))
        .arg(&path)
        .output()
        .expect("ffmpeg runs");
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    path
}

pub(in crate::api) const H264: [&str; 4] = [
    "-c:v",
    "libx264",
    "-bsf:v",
    "h264_metadata=sei_user_data=17ee8c60-f84d-11d9-8cd6-0800200c9a66+MDPM47.4999Winterthur",
];
const HEVC: [&str; 6] = ["-c:v", "libx265", "-x265-params", "log-level=none", "-tag:v", "hvc1"];

/// One asset of every kind, each of which tells of the place, by what it is.
pub(in crate::api) async fn library(app: &TestApp, user: &str) -> Vec<(&'static str, Uuid)> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let dir = dir.path();
    let png = fixtures::picture(dir, "a.png", 1);
    let heic = dir.join("a.heic");
    let made = Command::new("vips").args([OsStr::new("copy"), png.as_os_str(), heic.as_os_str()]).status();
    assert!(made.expect("vips runs").success());
    let jpeg = fixtures::picture(dir, "a.jpg", 0);
    fixtures::tag(&jpeg, &["-IPTC:City=Winterthur", "-Comment=47.4999 8.7245 Winterthur"]);
    let raw = fixtures::raw_with_preview(dir, "a.dng", 2);
    let edited = fixtures::picture(dir, "b.jpg", 3);
    let clip = film(dir, "clip.mp4", &H264);
    let (motion, _) = fixtures::motion_photo_with(dir, "c.jpg", 4, &clip);
    for photo in [&jpeg, &heic, &png, &raw, &edited, &motion] {
        tag(photo);
    }
    let clip = std::fs::read(clip).expect("the clip");
    assert!(std::fs::read(&motion).expect("the photo").ends_with(&clip), "it is still behind the photo");
    let (light, heavy, trimmed) =
        (film(dir, "light.mp4", &H264), film(dir, "heavy.mov", &HEVC), film(dir, "trimmed.mp4", &H264));
    fixtures::tag(&trimmed, &["-Comment=another file"]);
    let mut assets = Vec::new();
    for (kind, path) in [
        ("JPEG", &jpeg),
        ("HEIC", &heic),
        ("PNG", &png),
        ("RAW", &raw),
        ("edited", &edited),
        ("motion photo", &motion),
        ("light video", &light),
        ("heavy video", &heavy),
        ("trimmed video", &trimmed),
    ] {
        let found = look(path);
        let text = format!("{:?}", found.secrets);
        for secret in ["47", PLACE] {
            assert!(text.contains(secret), "the {kind} tells nothing that could be found: {text}");
        }
        assert!(found.secrets.iter().any(|secret| secret.contains("530") || secret.contains(":30")), "{kind}: {text}");
        let role = if kind.contains("video") { ResourceRole::Video } else { ResourceRole::Photo };
        let extension = path.extension().and_then(OsStr::to_str).expect("an extension");
        assets.push((kind, app.ingest(user, path, role, &format!("IMG_{}.{extension}", assets.len())).await));
    }
    assets
}

/// The hashes of all originals.
fn originals(app: &TestApp) -> BTreeMap<PathBuf, String> {
    fn walk(dir: &Path, found: &mut BTreeMap<PathBuf, String>) {
        for entry in std::fs::read_dir(dir).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(&path, found);
            } else {
                let hash = Storage::hash_file(&path).expect("readable").to_string();
                found.insert(path, hash);
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(&app.state().config().data_dir.join("originals"), &mut found);
    found
}

/// A server with one asset of every kind.
struct Copied {
    app: TestApp,
    anna: Session,
    library: Vec<(&'static str, Uuid)>,
    dir: TempDir,
    _running: Running,
}

impl Copied {
    async fn new() -> Self {
        let app = TestApp::new();
        let running = run_jobs(&app);
        let anna = app.sign_up("anna", false).await;
        let library = library(&app, &anna.id).await;
        let asset = |wanted| library.iter().find(|(kind, _)| *kind == wanted).expect("there").1;
        applied(&app, &anna, &set(asset("edited"), &turned(1))).await;
        applied(&app, &anna, &trim(asset("trimmed video"), (1000, 3000))).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        Self { app, anna, library, dir, _running: running }
    }

    /// What the copies that `body` orders of all assets tell.
    async fn tell(&self, mut body: Value) -> Vec<(&'static str, Found)> {
        let Self { app, anna, library, dir, .. } = self;
        body["assetIds"] = json!(library.iter().map(|(_, asset)| asset).collect::<Vec<_>>());
        let id = ordered(app, anna, &body).await;
        assert_eq!(done(app, anna, &id).await["failed"], json!([]), "{body}");
        let mut told = Vec::new();
        for (kind, asset) in library {
            let copy = get(app, anna, &format!("/api/copies/{id}/files/{asset}")).await;
            assert_eq!(copy.status, StatusCode::OK, "{kind}");
            let path = dir.path().join("copy");
            std::fs::write(&path, &copy.body).expect("written");
            told.push((*kind, look(&path)));
        }
        told
    }
}

#[tokio::test]
async fn a_copy_of_whatever_kind_tells_neither_the_place_nor_the_offset() {
    let copied = Copied::new().await;
    let before = originals(&copied.app);

    for order in [
        json!({ "longestSide": 2048 }),
        json!({ "longestSide": 4096, "text": "© Anna" }),
        json!({}),
        json!({ "text": "© Anna", "keepPlace": false }),
    ] {
        for (kind, found) in copied.tell(order.clone()).await {
            let is_video = kind.contains("video");
            assert_eq!(found.secrets, [""; 0], "{kind} with {order}");
            let allowed = if is_video { VIDEO_TAGS } else { PHOTO_TAGS };
            assert_eq!(found.beside(allowed), BTreeMap::new(), "{kind} with {order}");
            let taken = found.tags.get(if is_video { "QuickTime:CreateDate" } else { "ExifIFD:DateTimeOriginal" });
            assert_eq!(taken, Some(&json!("2024:07:01 12:30:05")), "{kind} with {order}");
        }
    }

    assert_eq!(originals(&copied.app), before, "every original stays as it is");
}

#[tokio::test]
async fn a_copy_that_keeps_the_place_tells_it_and_the_offset_and_nothing_else() {
    let copied = Copied::new().await;

    for order in [json!({ "keepPlace": true, "longestSide": 2048 }), json!({ "keepPlace": true })] {
        for (kind, found) in copied.tell(order.clone()).await {
            let told = Value::Object(found.tags).to_string();
            assert!(told.contains("47.49") && told.contains("8.72"), "{kind} with {order}: {told}");
            assert!(OFFSETS.iter().any(|offset| told.contains(offset)), "{kind} with {order}: {told}");
            assert!(!found.secrets.contains(&PLACE.to_owned()), "{kind} with {order}: {told}");
            assert!(!told.contains("Secret"), "{kind} with {order}: {told}");
        }
    }
}

#[tokio::test]
async fn a_copy_of_a_version_tells_neither_the_place_nor_the_offset() {
    let Copied { app, anna, library, dir, _running } = Copied::new().await;
    for (kind, asset) in library.into_iter().filter(|(kind, _)| !kind.contains("video")) {
        let mut kept = set(asset, &turned(3));
        kept["keep"] = json!({ "name": PLACE });
        applied(&app, &anna, &kept).await;
        applied(&app, &anna, &set(asset, &turned(2))).await;
        let versions = [0, 3].map(|quarters| json!({ "edit": turned(quarters) }));
        let mut order = json!({ "assetIds": [asset], "versions": versions });
        for side in [json!(2048), Value::Null] {
            order["longestSide"] = side;
            let id = ordered(&app, &anna, &order).await;
            assert_eq!(done(&app, &anna, &id).await["made"], 2, "{kind}");
            for version in 0..2 {
                let uri = format!("/api/copies/{id}/files/{asset}?version={version}");
                let copy = get(&app, &anna, &uri).await;
                assert_eq!(copy.status, StatusCode::OK, "{kind}");
                assert!(!format!("{:?}", copy.headers).contains(PLACE), "nor the name of the version");
                let path = dir.path().join("copy");
                std::fs::write(&path, &copy.body).expect("written");
                let found = look(&path);
                assert_eq!((found.secrets.len(), found.beside(PHOTO_TAGS)), (0, BTreeMap::new()), "{kind} {version}");
            }
            super::tests::delete(&app, &anna, &id).await;
        }
    }
}
