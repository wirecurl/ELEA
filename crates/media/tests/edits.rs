//! Draws edits with the real vips and compares them with the cases every client is tested against.

use std::ffi::OsStr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use elea_media::{EditedFiles, EditedPicture, Error, Limits, Media, Renditions, Tool, Tools};
use elea_protocol::{CropArea, PhotoEdit};
use serde::Deserialize;
use tempfile::TempDir;
use tokio::task::JoinSet;

#[derive(Debug, Clone, Deserialize)]
struct Case {
    width: u32,
    height: u32,
    edit: PhotoEdit,
    result: Size,
    points: Vec<Point>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
struct Size {
    width: u32,
    height: u32,
}

/// The point of the photo as displayed that the centre of a pixel of the result shows.
#[derive(Debug, Clone, Deserialize)]
struct Point {
    pixel: (u32, u32),
    shows: (f64, f64),
}

fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("../../protocol/edit-cases.json")).expect("the cases are readable")
}

fn media() -> Media {
    Media::new(Tools::default(), Limits::for_resources(None, NonZeroUsize::MIN))
}

fn tool<S: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = S>) {
    let output = Command::new(program).args(args).output().expect("the media tests need exiftool and vips");
    assert!(output.status.success(), "{program} failed: {}", String::from_utf8_lossy(&output.stderr));
}

/// Pixels as red, green and blue, row by row.
struct Pixels {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl Pixels {
    fn read(picture: &Path) -> Self {
        let ppm = picture.with_extension("ppm");
        tool("vips", [OsStr::new("copy"), picture.as_os_str(), ppm.as_os_str()]);
        let bytes = std::fs::read(&ppm).expect("readable");
        // The pixels are what is left after the header, whose size is the third line that is no comment.
        let mut fields = Vec::new();
        let mut at = 0;
        while fields.len() < 4 {
            let end = at + bytes[at..].iter().position(|byte| *byte == b'\n').expect("a header line");
            let line = std::str::from_utf8(&bytes[at..end]).expect("text");
            fields.extend(line.split_whitespace().take_while(|_| !line.starts_with('#')).map(str::to_owned));
            at = end + 1;
        }
        let number = |index: usize| fields[index].parse().expect("a number");
        Self { width: number(1), height: number(2), rgb: bytes[at..].to_vec() }
    }

    fn at(&self, (x, y): (u32, u32)) -> [u8; 3] {
        let start = usize::try_from((y * self.width + x) * 3).expect("small");
        self.rgb[start..start + 3].try_into().expect("a pixel")
    }
}

/// How much brighter one pixel is than the one before it.
fn step(side: u32) -> f64 {
    f64::from(240 / side.max(2))
}

/// A photo of `width` x `height` pixels as displayed whose red tells the column and green the row, stored turned as
/// `orientation` says.
fn photo(dir: &Path, width: u32, height: u32, orientation: u8) -> PathBuf {
    let (stored_width, stored_height) = if orientation > 4 { (height, width) } else { (width, height) };
    let (right, bottom) = (stored_width - 1, stored_height - 1);
    let mut ppm = format!("P6\n{stored_width} {stored_height}\n255\n").into_bytes();
    for y in 0..stored_height {
        for x in 0..stored_width {
            let (column, row) = match orientation {
                2 => (right - x, y),
                3 => (right - x, bottom - y),
                4 => (x, bottom - y),
                5 => (y, x),
                6 => (bottom - y, x),
                7 => (bottom - y, right - x),
                8 => (y, right - x),
                _ => (x, y),
            };
            let level = |at: u32, side: u32| u8::try_from(at * (240 / side.max(2))).expect("at most 240");
            ppm.extend([level(column, width), level(row, height), 128]);
        }
    }
    let (source, tiff) = (dir.join("photo.ppm"), dir.join("photo.tif"));
    std::fs::write(&source, ppm).expect("writable");
    tool("vips", [OsStr::new("copy"), source.as_os_str(), tiff.as_os_str()]);
    let tag = format!("-Orientation#={orientation}");
    tool("exiftool", [OsStr::new("-q"), OsStr::new("-overwrite_original"), OsStr::new(&tag), tiff.as_os_str()]);
    tiff
}

struct Out {
    dir: TempDir,
    full: PathBuf,
    thumbnail: PathBuf,
    preview: PathBuf,
}

impl Out {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = |name: &str| dir.path().join(name);
        Self { full: path("full.jpg"), thumbnail: path("thumbnail.jpg"), preview: path("preview.jpg"), dir }
    }

    async fn draw(&self, media: &Media, photo: &Path, edit: &PhotoEdit) -> Result<EditedPicture, Error> {
        let metadata = media.read(photo).await.expect("metadata");
        let renditions = Renditions { thumbnail: &self.thumbnail, preview: &self.preview };
        media.render_edit(photo, &metadata, edit, EditedFiles { full: &self.full, renditions }).await
    }

    fn files(&self) -> usize {
        std::fs::read_dir(self.dir.path()).expect("readable").count()
    }
}

async fn check(media: &Media, case: &Case, orientation: u8) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let out = Out::new();
    let source = photo(dir.path(), case.width, case.height, orientation);
    let drawn = out.draw(media, &source, &case.edit).await.expect("drawn");
    let said = format!("orientation {orientation}, {case:?}");
    assert_eq!((drawn.source_width, drawn.source_height), (case.width, case.height), "{said}");
    assert_eq!((drawn.width, drawn.height), (case.result.width, case.result.height), "{said}");
    assert_eq!(out.files(), 3, "nothing is left beside the pictures");
    let pixels = Pixels::read(&out.full);
    assert_eq!((pixels.width, pixels.height), (case.result.width, case.result.height), "{said}");
    for Point { pixel, shows } in &case.points {
        let [red, green, _] = pixels.at(*pixel);
        let expected = ((shows.0 - 0.5) * step(case.width), (shows.1 - 0.5) * step(case.height));
        let off = (f64::from(red) - expected.0).abs().max((f64::from(green) - expected.1).abs());
        // JPEG blurs the hard steps of a few pixels more than the soft ones of a larger picture.
        assert!(
            off <= if case.width > 10 { 3.0 } else { 12.0 },
            "{pixel:?} is {red}, {green} and not {expected:?}: {said}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn edits_are_drawn_as_the_protocol_defines_them() {
    let media = Arc::new(media());
    let mut checks = JoinSet::new();
    for case in cases() {
        let upright = case.edit.straighten == 0.0 && case.edit.crop == CropArea::WHOLE;
        for orientation in if upright { 1..=8 } else { 1..=1 } {
            let (media, case) = (Arc::clone(&media), case.clone());
            checks.spawn(async move { check(&media, &case, orientation).await });
            if checks.len() >= 8
                && let Some(checked) = checks.join_next().await
            {
                checked.expect("the case holds");
            }
        }
    }
    while let Some(checked) = checks.join_next().await {
        checked.expect("the case holds");
    }
}

#[tokio::test]
async fn the_full_picture_keeps_the_colour_profile_and_nothing_else() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = photo(dir.path(), 61, 43, 6);
    let wide = dir.path().join("wide.jpg");
    let input = [OsStr::new("icc_transform"), source.as_os_str(), wide.as_os_str(), OsStr::new("p3")];
    tool("vips", input.into_iter().chain([OsStr::new("--input-profile"), OsStr::new("srgb")]));
    tool(
        "exiftool",
        ["-q", "-overwrite_original", "-GPSLatitude=47", "-GPSLatitudeRef=N", "-Make=Elea", "-Orientation#=6"]
            .map(OsStr::new)
            .into_iter()
            .chain([wide.as_os_str()]),
    );
    let (media, out) = (media(), Out::new());

    out.draw(&media, &wide, &PhotoEdit { mirrored: true, ..PhotoEdit::NONE }).await.expect("drawn");

    let full = media.read(&out.full).await.expect("readable");
    assert!(full.raw.keys().any(|key| key.starts_with("ICC_Profile:")), "{:?}", full.raw.keys());
    assert!(!full.raw.keys().any(|key| key.contains("GPS") || key.ends_with(":Make") || key.ends_with(":Orientation")));
    let preview = media.read(&out.preview).await.expect("readable");
    assert!(!preview.raw.keys().any(|key| key.starts_with("ICC_Profile:")), "renditions are in sRGB");
}

#[tokio::test]
async fn transparency_becomes_white() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let clear = dir.path().join("clear.png");
    tool("vips", [OsStr::new("black"), clear.as_os_str(), "90".as_ref(), "60".as_ref(), "--bands=4".as_ref()]);
    let (media, out) = (media(), Out::new());

    let edit = PhotoEdit {
        straighten: 5.0,
        crop: CropArea { left: 0.2, top: 0.2, width: 0.6, height: 0.6 },
        ..PhotoEdit::NONE
    };
    out.draw(&media, &clear, &edit).await.expect("drawn");

    assert_eq!(Pixels::read(&out.full).at((20, 10)), [255; 3]);
}

#[tokio::test]
async fn a_photo_that_ends_early_is_not_drawn_and_leaves_nothing_behind() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = photo(dir.path(), 200, 120, 1);
    let jpeg = dir.path().join("photo.jpg");
    tool("vips", [OsStr::new("copy"), source.as_os_str(), jpeg.as_os_str()]);
    let bytes = std::fs::read(&jpeg).expect("readable");
    std::fs::write(&jpeg, &bytes[..bytes.len() * 2 / 3]).expect("writable");
    let (media, out) = (media(), Out::new());

    let result = out.draw(&media, &jpeg, &PhotoEdit::NONE.turned_by(1)).await;

    assert!(matches!(result, Err(Error::Failed { tool: Tool::Vips, .. })), "{result:?}");
    assert_eq!(out.files(), 0);
}
