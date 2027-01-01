//! Draws edits with the real vips and compares them with the cases every client is tested against.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use elea_color::{Cube, Develop, Grains, Patch, Space, Subject};
use elea_media::{
    Confine, EditedFiles, EditedPicture, Error, Limits, Media, Named, RawProcess, Renditions, Start, Tool, Tools,
    Workplaces,
};
use elea_protocol::{
    Adjustments, CropArea, Grain, Mask, PROCESS, Perspective, PhotoEdit, RedEye, RetouchPiece, RetouchSpot,
};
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

#[derive(Debug, Deserialize)]
struct PerspectiveCases {
    pictures: Vec<Case>,
}

fn cases() -> Vec<Case> {
    let read = "the cases are readable";
    let mut cases: Vec<Case> = serde_json::from_str(include_str!("../../protocol/edit-cases.json")).expect(read);
    let tilted: PerspectiveCases =
        serde_json::from_str(include_str!("../../protocol/perspective-cases.json")).expect(read);
    cases.extend(tilted.pictures);
    cases
}

fn confine() -> Confine {
    Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs")
}

/// Test files lie in the same place, so a rename reaches them.
fn workplaces() -> Workplaces {
    Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() }
}

fn media() -> Media {
    Media::new(Tools::default(), Limits::for_resources(None, NonZeroUsize::MIN), confine(), workplaces())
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
        // Saved as it is, a picture in CMYK would have 16 bits a channel with vips 8.15.
        tool("vips", [OsStr::new("colourspace"), picture.as_os_str(), ppm.as_os_str(), "srgb".as_ref()]);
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
        self.draw_with(media, photo, edit, Named::default()).await
    }

    async fn draw_with(
        &self,
        media: &Media,
        photo: &Path,
        edit: &PhotoEdit,
        named: Named,
    ) -> Result<EditedPicture, Error> {
        let metadata = media.read(photo).await.expect("metadata");
        let renditions = Renditions { thumbnail: &self.thumbnail, preview: &self.preview };
        let start = Start { process: RawProcess::Plain, data: None };
        let out = EditedFiles { full: &self.full, renditions };
        media.render_edit(photo, &metadata, start, edit, &named, out).await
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

    out.draw(&media, &wide, &PhotoEdit { mirrored: true, ..PhotoEdit::none() }).await.expect("drawn");

    let full = media.read(&out.full).await.expect("readable");
    assert!(full.raw.keys().any(|key| key.starts_with("ICC_Profile:")), "{:?}", full.raw.keys());
    assert!(!full.raw.keys().any(|key| key.contains("GPS") || key.ends_with(":Make") || key.ends_with(":Orientation")));
    let preview = media.read(&out.preview).await.expect("readable");
    assert!(!preview.raw.keys().any(|key| key.starts_with("ICC_Profile:")), "renditions are in sRGB");
}

/// vips keeps a picture that it reads more than once in a file when it is larger than 100 MB.
#[tokio::test]
async fn a_photo_that_vips_puts_aside_is_drawn() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("large.jpg");
    tool("vips", ["black", &path.display().to_string(), "6200", "6000", "--bands", "3"]);
    tool("exiftool", ["-q", "-overwrite_original", "-Orientation#=6", &path.display().to_string()]);
    let edit = PhotoEdit::none();
    let drawn = Out::new().draw(&media(), &path, &edit).await.expect("drawn");
    assert_eq!((drawn.source_width, drawn.source_height), (6000, 6200));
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
        ..PhotoEdit::none()
    };
    out.draw(&media, &clear, &edit).await.expect("drawn");

    assert_eq!(Pixels::read(&out.full).at((20, 10)), [255; 3]);
}

/// As good as none, so the picture is the same however it was drawn.
const FAINT: Perspective = Perspective { vertical: 0.01, horizontal: 0.0 };
/// It moves nothing out of a field.
const SLIGHT: Perspective = Perspective { vertical: 0.0, horizontal: 1.0 };

#[tokio::test]
async fn a_perspective_keeps_the_colours_of_every_kind_of_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (png, _) = fields(dir.path());
    let path = |name: &str| dir.path().join(name);
    let vips = |operation: &str, input: &Path, output: &str, rest: &[&str]| {
        let output = path(output);
        let files = [OsStr::new(operation), input.as_os_str(), output.as_os_str()];
        tool("vips", files.into_iter().chain(rest.iter().map(OsStr::new)));
        output
    };
    let wide = vips("icc_transform", &png, "wide.png", &["p3", "--input-profile=srgb"]);
    let grey = vips("colourspace", &png, "grey.png", &["b-w"]);
    let print = vips("icc_transform", &png, "print.tif", &["cmyk", "--input-profile=srgb"]);
    let deep = vips("cast", &vips("linear", &png, "deep.v", &["257", "0"]), "deep.tif", &["ushort"]);
    let floats = vips("cast", &png, "floats.tif", &["float"]);
    let half_clear = vips("bandjoin_const", &png, "half-clear.png", &["128"]);
    let half_clear_grey = vips("bandjoin_const", &grey, "half-clear-grey.png", &["128"]);
    let (media, out) = (media(), Out::new());
    let crop = CropArea { left: 0.1, top: 0.0, width: 0.7, height: 1.0 };
    for photo in [&png, &wide, &grey, &print, &deep, &floats, &half_clear, &half_clear_grey] {
        for edit in [PhotoEdit::none(), PhotoEdit { mirrored: true, quarter_turns: 1, crop, ..adjusted() }] {
            let name = photo.display();
            out.draw(&media, photo, &edit).await.expect("drawn");
            let plain = (Pixels::read(&out.full), media.read(&out.full).await.expect("metadata").raw);
            out.draw(&media, photo, &PhotoEdit { perspective: Some(FAINT), ..edit }).await.expect("drawn");
            let drawn = (Pixels::read(&out.full), media.read(&out.full).await.expect("metadata").raw);
            assert_eq!((drawn.0.width, drawn.0.height), (plain.0.width, plain.0.height), "{name}");
            let furthest = drawn.0.rgb.iter().zip(&plain.0.rgb).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(furthest <= Some(4), "{name} is {furthest:?} off");
            for key in ["ICC_Profile:ProfileDescription", "File:ColorComponents", "File:BitsPerSample"] {
                assert_eq!(drawn.1.get(key), plain.1.get(key), "{key} of {name}");
            }
        }
        out.draw(&media, photo, &PhotoEdit::none()).await.expect("drawn");
        let plain = Pixels::read(&out.full);
        let edit = PhotoEdit { perspective: Some(SLIGHT), ..PhotoEdit::none() };
        out.draw(&media, photo, &edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        for middle in (0..16).map(|field| (32 * field + 16, 16)) {
            let near = drawn.at(middle).iter().zip(plain.at(middle)).all(|(a, b)| a.abs_diff(b) <= 3);
            assert!(near, "{:?} instead of {:?}: {}", drawn.at(middle), plain.at(middle), photo.display());
        }
    }
}

#[tokio::test]
async fn an_empty_perspective_is_drawn_as_none() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = photo(dir.path(), 200, 120, 6);
    let crop = CropArea { left: 0.2, top: 0.2, width: 0.6, height: 0.6 };
    let edit = PhotoEdit { straighten: 5.0, crop, ..PhotoEdit::none() };
    let (media, out) = (media(), Out::new());
    out.draw(&media, &source, &edit).await.expect("drawn");
    let none = std::fs::read(&out.full).expect("readable");
    let edit = PhotoEdit { perspective: Some(Perspective::default()), ..edit };
    out.draw(&media, &source, &edit).await.expect("drawn");
    assert_eq!(std::fs::read(&out.full).expect("readable"), none);
}

/// Stripes a pixel wide are too fine to be drawn where the photo gets smaller. They have to run into one grey there and
/// not into other stripes.
#[tokio::test]
async fn fine_patterns_run_into_one_where_a_photo_gets_smaller() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = dir.path().join("stripes.ppm");
    let row: Vec<u8> = (0..1200).flat_map(|column| [if column % 2 == 0 { 40 } else { 200 }; 3]).collect();
    std::fs::write(&source, [b"P6\n1200 900\n255\n".as_slice(), &row.repeat(900)].concat()).expect("writable");
    let (media, out) = (media(), Out::new());
    let perspective = Some(Perspective { vertical: 100.0, horizontal: 100.0 });
    let mut contrasts = Vec::new();
    for (left, top) in [(0.05, 0.05), (0.79, 0.81)] {
        let crop = CropArea { left, top, width: 0.06, height: 0.06 };
        out.draw(&media, &source, &PhotoEdit { crop, perspective, ..PhotoEdit::none() }).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        let off = drawn.rgb.iter().map(|level| (f64::from(*level) - 120.0).powi(2)).sum::<f64>();
        contrasts.push((off / f64::from(3 * drawn.width * drawn.height)).sqrt());
    }
    assert!(contrasts[0] > 50.0 && contrasts[1] < 12.0, "{contrasts:?}");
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

    let result = out.draw(&media, &jpeg, &PhotoEdit::none().turned_by(1)).await;

    assert!(matches!(result, Err(Error::Failed { tool: Tool::Vips, .. })), "{result:?}");
    assert_eq!(out.files(), 0);
}

/// Fields of 32 x 32 pixels, each of one colour, as a PNG with 8 bits per channel.
fn fields(dir: &Path) -> (PathBuf, Vec<[u8; 3]>) {
    let levels = [16, 90, 170, 240];
    let colors: Vec<[u8; 3]> =
        levels.into_iter().flat_map(|red| levels.map(|green| [red, green, 220 - (red / 4 + green / 4)])).collect();
    let mut ppm = b"P6\n512 32\n255\n".to_vec();
    for _ in 0..32 {
        ppm.extend(colors.iter().flat_map(|color| [*color; 32]).flatten());
    }
    let (source, png) = (dir.join("fields.ppm"), dir.join("fields.png"));
    std::fs::write(&source, ppm).expect("writable");
    tool("vips", [OsStr::new("copy"), source.as_os_str(), png.as_os_str()]);
    (png, colors)
}

/// Has the numbers of a picture without a profile mean Display P3.
fn mean_display_p3(picture: &Path) {
    let (with_profile, icc) = (picture.with_extension("profile.png"), picture.with_extension("icc"));
    let files = [OsStr::new("icc_transform"), picture.as_os_str(), with_profile.as_os_str()];
    tool("vips", files.into_iter().chain(["p3", "--input-profile=srgb"].map(OsStr::new)));
    take_profile(&with_profile, &icc);
    give_profile(picture, &icc);
}

fn take_profile(picture: &Path, icc: &Path) {
    let read = ["-c", "exiftool -b -ICC_Profile \"$1\" > \"$2\"", "sh"].map(OsStr::new);
    tool("sh", read.into_iter().chain([picture.as_os_str(), icc.as_os_str()]));
}

fn give_profile(picture: &Path, icc: &Path) {
    let mut profile = std::ffi::OsString::from("-ICC_Profile<=");
    profile.push(icc);
    tool("exiftool", [OsStr::new("-q"), OsStr::new("-overwrite_original"), &profile, picture.as_os_str()]);
}

fn adjusted() -> PhotoEdit {
    let adjustments = serde_json::from_value(serde_json::json!({
        "exposure": 0.4, "contrast": 20, "temperature": 15, "vibrance": 25,
        "ranges": {"blue": {"luminance": -20}},
    }));
    PhotoEdit { adjustments: adjustments.expect("adjustments"), ..PhotoEdit::none() }
}

/// The middle of each field and what it should be, in the numbers of the file. JPEG keeps blue the least precisely.
fn assert_fields(picture: &Path, colors: &[[u8; 3]], edit: &Adjustments, space: Space) {
    let develop = Develop::new(edit, None).expect("a known look");
    let expected = develop.in_space(space);
    let pixels = Pixels::read(picture);
    for (field, color) in (0..).zip(colors) {
        let drawn = pixels.at((field * 32 + 16, 16)).map(f64::from);
        let expected = expected(color.map(|channel| f64::from(channel) / 255.0)).map(|channel| channel * 255.0);
        let apart = drawn.iter().zip(expected).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(apart < 5.0, "{color:?} is {drawn:?} instead of {expected:?}");
    }
}

#[tokio::test]
async fn light_and_colour_are_those_of_the_settings_whatever_the_file_holds() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (png, colors) = fields(dir.path());
    let path = |name: &str| dir.path().join(name);
    let vips = |operation: &str, input: &Path, output: &Path, rest: &[&str]| {
        tool(
            "vips",
            [OsStr::new(operation), input.as_os_str(), output.as_os_str()]
                .into_iter()
                .chain(rest.iter().map(OsStr::new)),
        );
    };
    let (alpha, deep, wide) = (path("alpha.png"), path("deep.tif"), path("wide.png"));
    vips("bandjoin_const", &png, &alpha, &["255"]);
    vips("linear", &png, &path("deep.v"), &["257", "0"]);
    vips("cast", &path("deep.v"), &deep, &["ushort"]);
    std::fs::copy(&png, &wide).expect("a copy");
    mean_display_p3(&wide);
    let (media, out, edit) = (media(), Out::new(), adjusted());
    let mut darker = edit.clone();
    (darker.adjustments.exposure, darker.adjustments.process) = (-1.5, Some(PROCESS));

    for (photo, space, edit) in [
        (&png, Space::Srgb, &edit),
        (&alpha, Space::Srgb, &edit),
        (&deep, Space::Srgb, &edit),
        (&wide, Space::DisplayP3, &edit),
        (&png, Space::Srgb, &darker),
        (&wide, Space::DisplayP3, &darker),
    ] {
        out.draw(&media, photo, edit).await.expect("drawn");
        assert_fields(&out.full, &colors, &edit.adjustments, space);
        let profile = media.read(&out.full).await.expect("readable").raw.keys().any(|key| key.starts_with("ICC_"));
        assert_eq!(profile, space == Space::DisplayP3, "the file keeps the profile it had");
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    display_p3: [f64; 3],
    srgb: [f64; 3],
}

/// Colours in 8 bits, as `crates/color` and every editor turn them into sRGB, and as vips does.
#[tokio::test]
async fn previews_of_wide_photos_are_what_editors_make_of_them() {
    let cases: Vec<Shown> =
        serde_json::from_str(include_str!("../../color/shown-cases.json")).expect("the cases are readable");
    let levels = |color: [f64; 3]| color.map(|channel| (channel * 255.0).round());
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (ppm, wide) = (dir.path().join("cases.ppm"), dir.path().join("cases.png"));
    let mut pixels = format!("P6\n{} 32\n255\n", 32 * cases.len()).into_bytes();
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 255")]
    let line = cases.iter().flat_map(|case| levels(case.display_p3).map(|level| level as u8).repeat(32));
    pixels.extend(line.collect::<Vec<_>>().repeat(32));
    std::fs::write(&ppm, pixels).expect("writable");
    tool("vips", [OsStr::new("copy"), ppm.as_os_str(), wide.as_os_str()]);
    mean_display_p3(&wide);
    let (media, preview) = (media(), dir.path().join("preview.jpg"));
    let metadata = media.read(&wide).await.expect("metadata");
    media.render_preview(&wide, &metadata, RawProcess::Plain, &preview).await.expect("drawn");

    let made = Pixels::read(&preview);
    for (field, case) in (0..).zip(&cases) {
        let made = made.at((field * 32 + 16, 16)).map(f64::from);
        let apart = made.iter().zip(levels(case.srgb)).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        // JPEG alone moves pure blue by two.
        assert!(apart < 3.0, "{case:?} is {made:?}");
    }
}

#[tokio::test]
async fn editors_get_a_preview_in_the_colours_that_edits_are_drawn_in() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (png, _) = fields(dir.path());
    let path = |name: &str| dir.path().join(name);
    let vips = |operation: &str, output: &str, rest: &[&str]| {
        let files = [OsStr::new(operation), png.as_os_str()];
        let output = path(output);
        tool("vips", files.into_iter().chain([output.as_os_str()]).chain(rest.iter().map(OsStr::new)));
    };
    vips("icc_transform", "p3.png", &["p3", "--input-profile=srgb"]);
    vips("icc_transform", "deep.tif", &["p3", "--input-profile=srgb", "--depth=16"]);
    vips("icc_transform", "srgb.png", &["srgb", "--input-profile=srgb"]);
    vips("icc_transform", "print.tif", &["cmyk", "--input-profile=srgb"]);
    vips("colourspace", "grey.png", &["b-w"]);
    // The same space under a name nobody knows, as phones have them.
    let icc = path("p3.icc");
    take_profile(&path("p3.png"), &icc);
    let mut profile = std::fs::read(&icc).expect("readable");
    let name = b"sP3C".map(|letter| [0, letter]).concat();
    let at = profile.windows(name.len()).position(|part| part == name).expect("the name of the profile");
    profile[at + 1] = b'X';
    std::fs::write(&icc, profile).expect("writable");
    std::fs::copy(path("p3.png"), path("other.png")).expect("a copy");
    give_profile(&path("other.png"), &icc);
    let (media, there) = (media(), Pixels::read(&path("p3.png")));

    for (photo, is_wide) in [
        ("p3.png", true),
        ("deep.tif", true),
        ("other.png", true),
        ("fields.png", false),
        ("srgb.png", false),
        ("print.tif", false),
        ("grey.png", false),
    ] {
        let (out, photo) = (Out::new(), path(photo));
        let metadata = media.read(&photo).await.expect("metadata");
        let made = media.render_wide_preview(&photo, &metadata, RawProcess::Plain, &out.preview).await.expect("drawn");
        assert_eq!((made, out.files()), (is_wide, usize::from(is_wide)), "{photo:?}");
        if is_wide {
            let raw = media.read(&out.preview).await.expect("readable").raw;
            assert!(raw.values().any(|value| value.as_str() == Some("sP3C")), "{photo:?}: {raw:?}");
            let made = Pixels::read(&out.preview);
            for middle in (16..512).step_by(32) {
                let (made, there) = (made.at((middle, 16)), there.at((middle, 16)));
                assert!(made.iter().zip(there).all(|(a, b)| a.abs_diff(b) < 10), "{photo:?}: {there:?} is {made:?}");
            }
        }
    }
}

#[tokio::test]
async fn photos_in_other_spaces_are_brought_into_one_that_holds_them() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (png, _) = fields(dir.path());
    let path = |name: &str| dir.path().join(name);
    tool("vips", [OsStr::new("colourspace"), png.as_os_str(), path("grey.png").as_os_str(), OsStr::new("b-w")]);
    tool(
        "vips",
        [OsStr::new("icc_transform"), png.as_os_str(), path("print.tif").as_os_str(), OsStr::new("cmyk")]
            .into_iter()
            .chain([OsStr::new("--input-profile=srgb")]),
    );
    let (media, out) = (media(), Out::new());
    let edit =
        PhotoEdit { straighten: 2.0, crop: CropArea { left: 0.2, top: 0.2, width: 0.6, height: 0.6 }, ..adjusted() };
    for name in ["grey.png", "print.tif"] {
        let drawn = out.draw(&media, &path(name), &edit).await.expect("drawn");
        assert_eq!((drawn.width, drawn.height), (307, 19), "{name}");
        let [red, green, blue] = Pixels::read(&out.full).at((20, 9));
        assert!(red > blue, "warmer, {name}: {red} {green} {blue}");
        assert_eq!(out.files(), 4, "the pictures and the pixels just read");
    }
}

#[tokio::test]
async fn a_look_that_is_not_there_is_not_drawn_without_it() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (png, _) = fields(dir.path());
    let look = serde_json::json!({"look": {"name": "Gone", "lut": "0".repeat(64), "strength": 100}});
    let edit = PhotoEdit { adjustments: serde_json::from_value(look).expect("a look"), ..PhotoEdit::none() };
    let out = Out::new();

    let result = out.draw(&media(), &png, &edit).await;

    assert!(matches!(result, Err(Error::UnknownLook(_))), "{result:?}");
    assert_eq!(out.files(), 0);
}

/// A dark room with a bright window at the right, in fields of 40 x 40 pixels.
fn room(dir: &Path) -> PathBuf {
    let mut ppm = b"P6\n1200 800\n255\n".to_vec();
    for (row, column) in (0..800).flat_map(|row| (0..1200).map(move |column| (row, column))) {
        let light = (row / 40 + column / 40) % 2 == 0;
        ppm.extend(match (column >= 720, light) {
            (true, true) => [214, 226, 244],
            (true, false) => [206, 219, 240],
            (false, true) => [66, 58, 50],
            (false, false) => [34, 30, 26],
        });
    }
    let (source, png) = (dir.join("room.ppm"), dir.join("room.png"));
    std::fs::write(&source, ppm).expect("writable");
    tool("vips", [OsStr::new("copy"), source.as_os_str(), png.as_os_str()]);
    png
}

#[tokio::test]
async fn even_light_is_that_of_the_whole_photo_however_it_is_cropped_and_stored() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let photo = room(dir.path());
    let deep = dir.path().join("deep.tif");
    tool(
        "vips",
        ["linear".as_ref(), photo.as_os_str(), dir.path().join("deep.v").as_os_str(), "257".as_ref(), "0".as_ref()],
    );
    tool("vips", ["cast".as_ref(), dir.path().join("deep.v").as_os_str(), deep.as_os_str(), OsStr::new("ushort")]);
    let (media, out) = (media(), Out::new());
    let adjustments = |light: serde_json::Value| serde_json::from_value(light).expect("adjustments");
    let even = PhotoEdit {
        adjustments: adjustments(serde_json::json!({"evenLight": 100, "exposure": -0.4})),
        ..PhotoEdit::none()
    };

    out.draw(&media, &photo, &even).await.expect("drawn");
    let whole = Pixels::read(&out.full);
    let plain = PhotoEdit { adjustments: adjustments(serde_json::json!({"exposure": -0.4})), ..PhotoEdit::none() };
    out.draw(&media, &photo, &plain).await.expect("drawn");
    let plain = Pixels::read(&out.full);
    let (room, window) = ((300, 420), (980, 420));
    assert!(whole.at(room)[1] > plain.at(room)[1] + 20, "{:?} {:?}", whole.at(room), plain.at(room));
    assert!(whole.at(window)[1] + 5 < plain.at(window)[1], "{:?} {:?}", whole.at(window), plain.at(window));

    // The room alone would be as dark everywhere and so gain other light.
    let crop = CropArea { left: 0.0, top: 0.25, width: 0.5, height: 0.5 };
    let cropped = PhotoEdit { mirrored: true, crop: CropArea { left: 0.5, ..crop }, ..even.clone() };
    for (photo, edit, place) in [
        (&deep, &even, (300, 420)),
        (&photo, &PhotoEdit { crop, ..even.clone() }, (300, 220)),
        (&photo, &cropped, (299, 220)),
    ] {
        out.draw(&media, photo, edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full).at(place);
        let near = drawn.iter().zip(whole.at(room)).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(near, "{drawn:?} instead of {:?}: {edit:?}", whole.at(room));
    }
}

#[tokio::test]
async fn detail_is_that_of_the_whole_photo_and_corners_are_those_of_what_is_left_of_it() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let photo = room(dir.path());
    let deep = dir.path().join("deep.tif");
    let sixteen = dir.path().join("deep.v");
    tool("vips", ["linear".as_ref(), photo.as_os_str(), sixteen.as_os_str(), "257".as_ref(), "0".as_ref()]);
    tool("vips", ["cast".as_ref(), sixteen.as_os_str(), deep.as_os_str(), OsStr::new("ushort")]);
    let (media, out) = (media(), Out::new());
    let edit = |settings: serde_json::Value| PhotoEdit {
        adjustments: serde_json::from_value(settings).expect("adjustments"),
        ..PhotoEdit::none()
    };
    let detail = serde_json::json!({"texture": 100, "clarity": 100, "dehaze": 20});

    out.draw(&media, &photo, &edit(detail.clone())).await.expect("drawn");
    let whole = Pixels::read(&out.full);
    let plain = Pixels::read(&photo);
    // Two fields beside each other, light and dark.
    let (light, dark) = ((300, 420), (340, 420));
    let apart = |pixels: &Pixels| pixels.at(light)[1].abs_diff(pixels.at(dark)[1]);
    assert!(apart(&whole) > apart(&plain) + 3, "{} {}", apart(&whole), apart(&plain));

    let crop = CropArea { left: 0.0, top: 0.25, width: 0.5, height: 0.5 };
    let cropped = PhotoEdit { crop, ..edit(detail.clone()) };
    let mirrored = PhotoEdit { mirrored: true, crop: CropArea { left: 0.5, ..crop }, ..edit(detail.clone()) };
    for (photo, edit, place) in
        [(&deep, &edit(detail), light), (&photo, &cropped, (300, 220)), (&photo, &mirrored, (299, 220))]
    {
        out.draw(&media, photo, edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full).at(place);
        let near = drawn.iter().zip(whole.at(light)).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(near, "{drawn:?} instead of {:?}: {edit:?}", whole.at(light));
    }

    let grey = dir.path().join("grey.png");
    tool(
        "vips",
        ["linear".as_ref(), photo.as_os_str(), grey.as_os_str(), "0".as_ref(), "160".as_ref(), "--uchar".as_ref()],
    );
    let crop = CropArea { left: 0.0, top: 0.0, width: 0.4, height: 0.6 };
    for settings in [
        serde_json::json!({"vignette": {"amount": -80}}),
        serde_json::json!({"vignette": {"amount": -80}, "clarity": 30}),
    ] {
        for geometry in [
            PhotoEdit { crop, ..PhotoEdit::none() },
            PhotoEdit { crop, quarter_turns: 1, ..PhotoEdit::none() },
            PhotoEdit { crop, quarter_turns: 2, mirrored: true, straighten: 5.0, ..PhotoEdit::none() },
        ] {
            let edit = PhotoEdit { adjustments: edit(settings.clone()).adjustments, ..geometry };
            out.draw(&media, &grey, &edit).await.expect("drawn");
            let drawn = Pixels::read(&out.full);
            let (right, bottom) = (drawn.width - 1, drawn.height - 1);
            let corners = [(0, 0), (right, 0), (0, bottom), (right, bottom)].map(|place| drawn.at(place)[1]);
            assert!(
                corners.iter().all(|corner| *corner < 90 && corner.abs_diff(corners[0]) < 3),
                "{corners:?} {edit:?}"
            );
            assert_eq!(drawn.at((right / 2, bottom / 2)), [160; 3], "{edit:?}");
        }
    }
}

/// Grey as a camera would see it in the dark, with a bright field in the middle.
fn noisy(dir: &Path) -> PathBuf {
    let mut ppm = b"P6\n600 400\n255\n".to_vec();
    for index in 0..600 * 400_u32 {
        let (column, row) = (index % 600, index / 600);
        let level = if (200..400).contains(&column) && (100..300).contains(&row) { 170 } else { 70 };
        for channel in 0..3 {
            let more = (index * 3 + channel).wrapping_mul(0x9E37_79B1);
            let more = (more ^ (more >> 15)).wrapping_mul(0x2C1B_3C6D);
            ppm.push(level - 12 + u8::try_from((more ^ (more >> 13)) % 25).expect("a byte"));
        }
    }
    let (source, png) = (dir.join("noisy.ppm"), dir.join("noisy.png"));
    std::fs::write(&source, ppm).expect("writable");
    tool("vips", [OsStr::new("copy"), source.as_os_str(), png.as_os_str()]);
    png
}

/// How far the greens of 80 x 80 pixels around a place are from their mean.
fn spread(pixels: &Pixels, (x, y): (u32, u32)) -> f64 {
    let greens = (y - 40..y + 40).flat_map(|row| (x - 40..x + 40).map(move |column| (column, row)));
    let greens: Vec<_> = greens.map(|place| f64::from(pixels.at(place)[1])).collect();
    let mean = greens.iter().sum::<f64>() / 6400.0;
    (greens.iter().map(|green| (green - mean).powi(2)).sum::<f64>() / 6400.0).sqrt()
}

#[tokio::test]
async fn noise_goes_and_edges_get_sharper_in_every_kind_of_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let png = noisy(dir.path());
    let vips = |operation: &str, input: &Path, output: &str, rest: &[&str]| {
        let output = dir.path().join(output);
        let files = [OsStr::new(operation), input.as_os_str(), output.as_os_str()];
        tool("vips", files.into_iter().chain(rest.iter().map(OsStr::new)));
        output
    };
    let wide = vips("icc_transform", &png, "wide.png", &["p3", "--input-profile=srgb"]);
    let grey = vips("colourspace", &png, "grey.png", &["b-w"]);
    let print = vips("icc_transform", &png, "print.tif", &["cmyk", "--input-profile=srgb"]);
    let deep = vips("cast", &vips("linear", &png, "deep.v", &["257", "0"]), "deep.tif", &["ushort"]);
    let soft = vips("gaussblur", &png, "soft.png", &["2"]);
    let (media, out) = (media(), Out::new());
    let edit = |settings: serde_json::Value| PhotoEdit {
        adjustments: serde_json::from_value(settings).expect("adjustments"),
        ..PhotoEdit::none()
    };
    let calm = edit(serde_json::json!({"noise": 70, "colorNoise": 70}));
    for photo in [&png, &wide, &grey, &print, &deep] {
        out.draw(&media, photo, &PhotoEdit::none()).await.expect("drawn");
        let plain = Pixels::read(&out.full);
        out.draw(&media, photo, &calm).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        for place in [(100, 200), (300, 200)] {
            let (before, after) = (spread(&plain, place), spread(&drawn, place));
            assert!(after < 0.35 * before, "{after:.1} of {before:.1} is left in {}", photo.display());
        }
        let edge = i32::from(drawn.at((210, 200))[1]) - i32::from(drawn.at((190, 200))[1]);
        assert!(edge > 85, "{edge} in {}", photo.display());
    }

    let steep = |pixels: &Pixels| i32::from(pixels.at((203, 200))[1]) - i32::from(pixels.at((197, 200))[1]);
    out.draw(&media, &soft, &PhotoEdit::none()).await.expect("drawn");
    let plain = steep(&Pixels::read(&out.full));
    out.draw(&media, &soft, &edit(serde_json::json!({"sharpness": {"amount": 100, "radius": 2}})))
        .await
        .expect("drawn");
    let sharp = steep(&Pixels::read(&out.full));
    assert!(sharp > plain + 5, "{sharp} and {plain}");
}

#[tokio::test]
async fn sharpness_and_noise_go_by_the_whole_photo_and_change_no_colour() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (media, out) = (media(), Out::new());
    let settings = serde_json::json!({"noise": 60, "colorNoise": 60, "sharpness": {"amount": 60}});
    let detail = PhotoEdit { adjustments: serde_json::from_value(settings).expect("adjustments"), ..PhotoEdit::none() };
    let photo = noisy(dir.path());
    out.draw(&media, &photo, &detail).await.expect("drawn");
    let whole = Pixels::read(&out.full);
    let crop = CropArea { left: 0.34, top: 0.26, width: 0.4, height: 0.4 };
    out.draw(&media, &photo, &PhotoEdit { crop, ..detail.clone() }).await.expect("drawn");
    let cropped = Pixels::read(&out.full);
    for place in [(0, 0), (239, 0), (0, 159), (120, 80), (196, 100)] {
        let (is, shown) = (cropped.at(place), whole.at((place.0 + 204, place.1 + 104)));
        assert!(is.iter().zip(shown).all(|(a, b)| a.abs_diff(b) <= 4), "{is:?} instead of {shown:?} at {place:?}");
    }

    // Even fields hold nothing for it to change.
    let (even, colors) = fields(dir.path());
    out.draw(&media, &even, &PhotoEdit::none()).await.expect("drawn");
    let plain = Pixels::read(&out.full);
    out.draw(&media, &even, &detail).await.expect("drawn");
    let drawn = Pixels::read(&out.full);
    for (field, color) in (0..).zip(&colors) {
        let middle = (field * 32 + 16, 16);
        assert_eq!(drawn.at(middle), plain.at(middle), "{color:?}");
    }
}

#[tokio::test]
async fn grain_is_that_of_what_is_left_of_the_photo_in_every_picture_of_it() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (media, out) = (media(), Out::new());
    let (width, height) = (2400, 1800);
    let source = dir.path().join("grey.ppm");
    std::fs::write(&source, [b"P6\n2400 1800\n255\n".as_slice(), &vec![160; 3 * width * height]].concat())
        .expect("writable");
    let [eight, floats, sixteen] = ["eight.png", "floats.v", "sixteen.tif"].map(|name| dir.path().join(name));
    tool("vips", [OsStr::new("copy"), source.as_os_str(), eight.as_os_str()]);
    tool("vips", ["linear".as_ref(), source.as_os_str(), floats.as_os_str(), "257".as_ref(), "0".as_ref()]);
    tool("vips", ["cast".as_ref(), floats.as_os_str(), sixteen.as_os_str(), "ushort".as_ref()]);
    let grain = Grain { amount: 60.0, size: 70.0, ..Grain::default() };
    let crop = CropArea { left: 0.25, top: 0.0, width: 0.5, height: 0.6 };
    for (photo, geometry) in [
        (&eight, PhotoEdit::none()),
        (&eight, PhotoEdit { crop, quarter_turns: 1, mirrored: true, straighten: 5.0, ..PhotoEdit::none() }),
        (&sixteen, PhotoEdit { crop, ..PhotoEdit::none() }),
    ] {
        let edit = PhotoEdit { adjustments: Adjustments { grain, ..Adjustments::default() }, ..geometry };
        out.draw(&media, photo, &edit).await.expect("drawn");
        // The smaller ones are compressed far more.
        for (picture, part) in [(&out.full, 0.25), (&out.preview, 0.4), (&out.thumbnail, 0.7)] {
            let drawn = Pixels::read(picture);
            let mut expected = vec![160; drawn.rgb.len()];
            let grains = Grains::new(&grain, (drawn.width, drawn.height)).expect("an amount");
            grains.apply_8(&mut expected, 3, 0);
            let mean = |parts: &mut dyn Iterator<Item = u8>| {
                parts.map(f64::from).sum::<f64>() / f64::from(3 * drawn.width * drawn.height)
            };
            let moved = mean(&mut drawn.rgb.iter().map(|level| level.abs_diff(160)));
            let off = mean(&mut drawn.rgb.iter().zip(&expected).map(|(level, expected)| level.abs_diff(*expected)));
            assert!(moved > 5.0 && off < part * moved, "{}: {moved} {off}, {edit:?}", picture.display());
        }
    }
}

#[tokio::test]
async fn masks_lie_in_the_whole_photo_however_it_is_cropped_and_stored() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let photo = room(dir.path());
    let (deep, sixteen) = (dir.path().join("deep.tif"), dir.path().join("deep.v"));
    tool("vips", ["linear".as_ref(), photo.as_os_str(), sixteen.as_os_str(), "257".as_ref(), "0".as_ref()]);
    tool("vips", ["cast".as_ref(), sixteen.as_os_str(), deep.as_os_str(), OsStr::new("ushort")]);
    let (media, out) = (media(), Out::new());
    let masks = serde_json::json!([
        {
            "gradient": { "from": [0.0, 0.3], "to": [0.0, 0.34] },
            "brightness": { "low": 60, "high": 100 },
            "adjustments": { "exposure": -2 },
        },
        { "circle": { "centre": [0.25, 0.5], "radii": [0.1, 0.1], "feather": 10 }, "adjustments": { "exposure": 1.5 } },
    ]);
    let masks: Option<Vec<Mask>> = Some(serde_json::from_value(masks).expect("masks"));
    let edit = PhotoEdit { masks, ..PhotoEdit::none() };
    let plain = Pixels::read(&photo);

    out.draw(&media, &photo, &edit).await.expect("drawn");
    let whole = Pixels::read(&out.full);
    let green = |pixels: &Pixels, at| i16::from(pixels.at(at)[1]);
    let (window, room, below, circle) = ((980, 180), (300, 180), (980, 700), (300, 620));
    assert!(green(&whole, window) < green(&plain, window) - 80, "{:?}", whole.at(window));
    for untouched in [room, below] {
        assert!((green(&whole, untouched) - green(&plain, untouched)).abs() <= 4, "{:?}", whole.at(untouched));
    }
    assert!(green(&whole, circle) > green(&plain, circle) + 15, "{:?}", whole.at(circle));

    let crop = CropArea { left: 0.0, top: 0.0, width: 1.0, height: 0.5 };
    let turned = PhotoEdit { quarter_turns: 2, crop: CropArea { top: 0.5, ..crop }, ..edit.clone() };
    for (photo, edit, place) in
        [(&deep, &edit, window), (&photo, &PhotoEdit { crop, ..edit.clone() }, window), (&photo, &turned, (219, 219))]
    {
        out.draw(&media, photo, edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full).at(place);
        let near = drawn.iter().zip(whole.at(window)).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(near, "{drawn:?} instead of {:?}: {edit:?}", whole.at(window));
    }
}

#[tokio::test]
async fn a_mask_is_left_in_the_colours_of_its_range() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let photo = room(dir.path());
    let (media, out) = (media(), Out::new());
    let plain = Pixels::read(&photo);
    let (window, room, above) = ((980, 700), (300, 700), (980, 100));
    for (chosen, other) in [(window, room), (room, window)] {
        let [red, green, blue, ..] = plain.at(chosen)[..] else { panic!("no colour") };
        let color = Patch::range(&[red, green, blue, 255], Space::Srgb).expect("a colour");
        let masks = serde_json::json!([{
            "gradient": { "from": [0.0, 0.34], "to": [0.0, 0.3] },
            "color": color,
            "adjustments": { "exposure": -2 },
        }]);
        let edit = PhotoEdit { masks: Some(serde_json::from_value(masks).expect("masks")), ..PhotoEdit::none() };
        out.draw(&media, &photo, &edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        let green = |pixels: &Pixels, at| i16::from(pixels.at(at)[1]);
        assert!(green(&drawn, chosen) < green(&plain, chosen) * 3 / 4, "{:?}", drawn.at(chosen));
        for untouched in [other, above] {
            assert!((green(&drawn, untouched) - green(&plain, untouched)).abs() <= 4, "{:?}", drawn.at(untouched));
        }
    }
}

/// The look of the photo counts for its masks, too, also where its table was imported.
#[tokio::test]
async fn a_mask_is_drawn_with_the_imported_look_of_its_photo() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let photo = room(dir.path());
    let swap = b"LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n";
    let cube = Arc::new(Cube::parse(swap).expect("a table").0);
    let look = serde_json::json!({"look": {"name": "Swap", "lut": "0".repeat(64), "strength": 100}});
    let whole = serde_json::json!([{
        "gradient": { "from": [0, 2], "to": [0, 3] }, "adjustments": { "exposure": -0.5 },
    }]);
    let masked = PhotoEdit {
        adjustments: serde_json::from_value(look.clone()).expect("a look"),
        masks: Some(serde_json::from_value(whole).expect("masks")),
        ..PhotoEdit::none()
    };
    let mut darker = look;
    darker["exposure"] = serde_json::json!(-0.5);
    let darker = PhotoEdit { adjustments: serde_json::from_value(darker).expect("adjustments"), ..PhotoEdit::none() };
    let (media, out) = (media(), Out::new());
    let named = Named { look: Some(cube), ..Named::default() };
    let mut drawn = Vec::new();
    for edit in [&masked, &darker] {
        out.draw_with(&media, &photo, edit, named.clone()).await.expect("drawn");
        drawn.push(Pixels::read(&out.full).at((980, 420)));
    }
    assert!(drawn[0][0] > drawn[0][2] + 10, "red and blue changed places: {drawn:?}");
    assert!(drawn[0].iter().zip(drawn[1]).all(|(a, b)| a.abs_diff(b) <= 2), "{drawn:?}");
}

/// The window of [`room`], which a map has wrong by a few pixels, darkened up to its edge.
#[tokio::test]
async fn a_subject_lies_in_the_whole_photo_however_it_is_cropped_and_stored() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let photo = room(dir.path());
    let (deep, sixteen) = (dir.path().join("deep.tif"), dir.path().join("deep.v"));
    tool("vips", ["linear".as_ref(), photo.as_os_str(), sixteen.as_os_str(), "257".as_ref(), "0".as_ref()]);
    tool("vips", ["cast".as_ref(), sixteen.as_os_str(), deep.as_os_str(), OsStr::new("ushort")]);
    let stored = dir.path().join("turned.tif");
    tool("vips", ["rot".as_ref(), photo.as_os_str(), stored.as_os_str(), OsStr::new("d90")]);
    tool("exiftool", ["-q".as_ref(), "-overwrite_original".as_ref(), "-Orientation#=8".as_ref(), stored.as_os_str()]);

    let (media, out) = (media(), Out::new());
    let masks = serde_json::json!([{ "subject": { "map": "0a".repeat(32) }, "adjustments": { "exposure": -2 } }]);
    let edit = PhotoEdit { masks: Some(serde_json::from_value(masks).expect("masks")), ..PhotoEdit::none() };
    let cells = (0..200).flat_map(|_| (0..300).map(|column| if column < 182 { 0 } else { 255 })).collect();
    let named = Named { look: None, subjects: HashMap::from([("0a".repeat(32), subject(cells))]) };

    let missing = out.draw(&media, &photo, &edit).await;
    assert!(matches!(missing, Err(Error::MissingSubject(_))), "{missing:?}");
    assert_eq!(out.files(), 0);

    let plain = Pixels::read(&photo);
    let green = |pixels: &Pixels, at| i16::from(pixels.at(at)[1]);
    let crop = CropArea { left: 0.5, top: 0.0, width: 0.5, height: 0.5 };
    let turned = PhotoEdit { quarter_turns: 2, ..edit.clone() };
    let as_it_is = |at: (u32, u32)| at;
    let cropped = |(x, y): (u32, u32)| (x - 600, y);
    let around = |(x, y): (u32, u32)| (1199 - x, 799 - y);
    for (photo, edit, place) in [
        (&photo, &edit, &as_it_is as &dyn Fn(_) -> _),
        (&deep, &edit, &as_it_is),
        (&stored, &edit, &as_it_is),
        (&photo, &PhotoEdit { crop, ..edit.clone() }, &cropped),
        (&photo, &turned, &around),
    ] {
        out.draw_with(&media, photo, edit, named.clone()).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        for (at, is_subject) in [((740, 100), true), ((1100, 300), true), ((700, 100), false), ((620, 300), false)] {
            let (before, after) = (green(&plain, at), green(&drawn, place(at)));
            let fits = if is_subject { after < before - 80 } else { (after - before).abs() <= 4 };
            assert!(fits, "{at:?} was {before} and is {after}: {}, {edit:?}", photo.display());
        }
    }
}

/// The window of [`room`] and the wall beside it, each with a mask of its own.
#[tokio::test]
async fn masks_of_two_subjects_are_drawn_where_each_of_them_is() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let photo = room(dir.path());
    let deep = dir.path().join("deep.tif");
    let sixteen = dir.path().join("deep.v");
    tool("vips", ["linear".as_ref(), photo.as_os_str(), sixteen.as_os_str(), "257".as_ref(), "0".as_ref()]);
    tool("vips", ["cast".as_ref(), sixteen.as_os_str(), deep.as_os_str(), OsStr::new("ushort")]);
    let (media, out) = (media(), Out::new());
    let [window, wall] = ["0a", "5b"].map(|name| name.repeat(32));
    let masks = serde_json::json!([
        { "subject": { "map": wall }, "adjustments": { "exposure": 1 } },
        { "subject": { "map": window }, "adjustments": { "exposure": -2 } },
    ]);
    let edit = PhotoEdit { masks: Some(serde_json::from_value(masks).expect("masks")), ..PhotoEdit::none() };
    let right_of = |edge: u32, right: u8| {
        let cell = move |column: u32| if column < edge { 255 - right } else { right };
        subject((0..200).flat_map(|_| (0..300).map(cell)).collect())
    };
    let subjects = HashMap::from([(window.clone(), right_of(180, 255)), (wall.clone(), right_of(180, 0))]);

    for name in [&window, &wall] {
        let mut subjects = subjects.clone();
        subjects.remove(name);
        let missing = out.draw_with(&media, &photo, &edit, Named { look: None, subjects }).await;
        assert!(matches!(missing, Err(Error::MissingSubject(_))), "{missing:?}");
        assert_eq!(out.files(), 0);
    }

    let plain = Pixels::read(&photo);
    for photo in [&photo, &deep] {
        let named = Named { look: None, subjects: subjects.clone() };
        out.draw_with(&media, photo, &edit, named).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        for (at, is_window) in [((740, 100), true), ((1100, 300), true), ((700, 100), false), ((620, 300), false)] {
            let (before, after) = (plain.at(at)[1], drawn.at(at)[1]);
            let fits = if is_window { after < before - 80 } else { after > before + 8 };
            assert!(fits, "{at:?} was {before} and is {after}: {}", photo.display());
        }
    }
}

fn subject(cells: Vec<u8>) -> Subject {
    Subject::new((300, 200), cells).expect("a map")
}

/// One that shows its patch as it is.
fn copied(at: [f64; 2], radius: f64, from: [f64; 2]) -> RetouchSpot {
    RetouchSpot { radius, copies: true, pieces: vec![RetouchPiece { points: vec![at], from }] }
}

#[tokio::test]
async fn spots_lie_in_the_photo_as_it_is_displayed_and_go_with_it() {
    let (media, out) = (media(), Out::new());
    let (width, height) = (120, 80);
    // The pixel at 60, 36 shows the one at 90, 48.
    let edit = PhotoEdit { retouch: Some(vec![copied([0.504, 0.304], 0.05, [0.25, 0.1])]), ..PhotoEdit::none() };
    let expected = [90 * 2, 48 * 3];
    let near = |[red, green, _]: [u8; 3]| red.abs_diff(expected[0]) <= 4 && green.abs_diff(expected[1]) <= 4;
    for orientation in 1..=8 {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let source = photo(dir.path(), width, height, orientation);
        out.draw(&media, &source, &edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        assert!(near(drawn.at((60, 36))), "orientation {orientation}: {:?}", drawn.at((60, 36)));
        let [red, green, _] = drawn.at((60, 50));
        assert!(red.abs_diff(120) <= 4 && green.abs_diff(150) <= 4, "what is beside it stays: {red}, {green}");
    }
    let dir = tempfile::tempdir().expect("a temporary directory");
    let source = photo(dir.path(), width, height, 1);
    let crop = CropArea { left: 0.25, top: 0.25, width: 0.5, height: 0.5 };
    let tilted = Some(Perspective { vertical: 0.01, horizontal: 0.0 });
    for (geometry, place) in [
        (PhotoEdit { mirrored: true, ..edit.clone() }, (59, 36)),
        (PhotoEdit { quarter_turns: 1, ..edit.clone() }, (43, 60)),
        (PhotoEdit { crop, ..edit.clone() }, (30, 16)),
        (PhotoEdit { perspective: tilted, ..edit.clone() }, (60, 36)),
    ] {
        out.draw(&media, &source, &geometry).await.expect("drawn");
        let drawn = Pixels::read(&out.full).at(place);
        assert!(near(drawn), "{drawn:?}: {geometry:?}");
    }
}

#[tokio::test]
async fn spots_are_drawn_into_every_kind_of_file_and_leave_the_rest() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (png, _) = fields(dir.path());
    let vips = |operation: &str, input: &Path, output: &str, rest: &[&str]| {
        let output = dir.path().join(output);
        let files = [OsStr::new(operation), input.as_os_str(), output.as_os_str()];
        tool("vips", files.into_iter().chain(rest.iter().map(OsStr::new)));
        output
    };
    let wide = vips("icc_transform", &png, "wide.png", &["p3", "--input-profile=srgb"]);
    let grey = vips("colourspace", &png, "grey.png", &["b-w"]);
    let print = vips("icc_transform", &png, "print.tif", &["cmyk", "--input-profile=srgb"]);
    let deep = vips("cast", &vips("linear", &png, "deep.v", &["257", "0"]), "deep.tif", &["ushort"]);
    let half_clear = vips("bandjoin_const", &png, "half-clear.png", &["128"]);
    let (media, out) = (media(), Out::new());
    // The middle of the third field shows that of the eleventh.
    let edit =
        PhotoEdit { retouch: Some(vec![copied([80.0 / 512.0, 16.0 / 512.0], 0.029, [0.5, 0.0])]), ..PhotoEdit::none() };
    for photo in [&png, &wide, &grey, &print, &deep, &half_clear] {
        out.draw(&media, photo, &PhotoEdit::none()).await.expect("drawn");
        let plain = Pixels::read(&out.full);
        out.draw(&media, photo, &edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        for field in 0..16 {
            let shown = plain.at((32 * if field == 2 { 10 } else { field } + 16, 16));
            let is = drawn.at((32 * field + 16, 16));
            let near = is.iter().zip(shown).all(|(a, b)| a.abs_diff(b) <= 4);
            assert!(near, "{is:?} instead of {shown:?} in field {field} of {}", photo.display());
        }
    }
}

/// A red pupil with a glint in a photo of skin of 480 x 320 pixels, and what makes it dark.
fn red_eye(dir: &Path) -> (PathBuf, PhotoEdit) {
    let color = |x: i32, y: i32| match (x - 320).pow(2) + (y - 120).pow(2) {
        0..30 => [250, 250, 250],
        30..330 => [200, 40, 44],
        _ => [214, 170, 148],
    };
    let mut ppm = b"P6\n480 320\n255\n".to_vec();
    ppm.extend((0..320).flat_map(|y| (0..480).flat_map(move |x| color(x, y))));
    let (source, png) = (dir.join("eye.ppm"), dir.join("eye.png"));
    std::fs::write(&source, ppm).expect("writable");
    tool("vips", [OsStr::new("copy"), source.as_os_str(), png.as_os_str()]);
    let eye = RedEye { at: [320.5 / 480.0, 120.5 / 480.0], radius: 0.05, least: 1.8 };
    (png, PhotoEdit { eyes: Some(vec![eye]), ..PhotoEdit::none() })
}

#[tokio::test]
async fn red_eyes_get_dark_and_go_with_the_photo() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (source, edit) = red_eye(dir.path());
    let (media, out) = (media(), Out::new());
    let tilted = Some(Perspective { vertical: 0.01, horizontal: 0.0 });
    let crop = CropArea { left: 0.5, top: 0.0, width: 0.5, height: 1.0 };
    for (geometry, [glint, pupil, skin]) in [
        (edit.clone(), [(320, 120), (332, 124), (240, 120)]),
        (PhotoEdit { mirrored: true, ..edit.clone() }, [(159, 120), (147, 124), (239, 120)]),
        (PhotoEdit { quarter_turns: 1, ..edit.clone() }, [(199, 320), (195, 332), (199, 240)]),
        (PhotoEdit { crop, ..edit.clone() }, [(80, 120), (92, 124), (20, 120)]),
        (PhotoEdit { perspective: tilted, ..edit.clone() }, [(320, 120), (332, 124), (240, 120)]),
    ] {
        out.draw(&media, &source, &geometry).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        let [glint, pupil, skin] = [glint, pupil, skin].map(|at| drawn.at(at));
        assert!(glint.iter().all(|value| *value > 215), "{glint:?}: {geometry:?}");
        assert!(pupil.iter().all(|value| *value < 60), "{pupil:?}: {geometry:?}");
        assert!(skin.iter().zip([214, 170, 148]).all(|(a, b)| a.abs_diff(b) <= 4), "{skin:?}: {geometry:?}");
    }
}

#[tokio::test]
async fn red_eyes_are_darkened_after_the_spots_and_before_light_and_colour() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (source, edit) = red_eye(dir.path());
    let (media, out) = (media(), Out::new());
    // The spot shows skin in the place of the pupil, which leaves nothing to darken.
    let gone =
        PhotoEdit { retouch: Some(vec![copied([320.5 / 480.0, 120.5 / 480.0], 0.05, [-0.3, 0.1])]), ..edit.clone() };
    out.draw(&media, &source, &gone).await.expect("drawn");
    let shown = Pixels::read(&out.full).at((332, 124));
    assert!(shown.iter().zip([214, 170, 148]).all(|(a, b)| a.abs_diff(b) <= 4), "{shown:?}");
    // Warm light makes skin as red as the pupil was: what is red is told in the file.
    let warm = Adjustments { temperature: 100.0, saturation: 60.0, ..Adjustments::default() };
    for eyes in [None, edit.eyes.clone()] {
        let lit = PhotoEdit { adjustments: warm.clone(), eyes, ..PhotoEdit::none() };
        out.draw(&media, &source, &lit).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        let (pupil, skin) = (drawn.at((332, 124)), drawn.at((240, 120)));
        assert_eq!(pupil[0] < 80, lit.eyes.is_some(), "{pupil:?}");
        assert!(skin[0] > 220 && skin[2] < 140, "{skin:?}");
    }
}

#[tokio::test]
async fn red_eyes_are_darkened_in_every_kind_of_file_and_in_a_grey_one_nothing_is() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (png, edit) = red_eye(dir.path());
    let vips = |operation: &str, input: &Path, output: &str, rest: &[&str]| {
        let output = dir.path().join(output);
        let files = [OsStr::new(operation), input.as_os_str(), output.as_os_str()];
        tool("vips", files.into_iter().chain(rest.iter().map(OsStr::new)));
        output
    };
    let wide = vips("icc_transform", &png, "wide.png", &["p3", "--input-profile=srgb"]);
    let print = vips("icc_transform", &png, "print.tif", &["cmyk", "--input-profile=srgb"]);
    let deep = vips("cast", &vips("linear", &png, "deep.v", &["257", "0"]), "deep.tif", &["ushort"]);
    let grey = vips("colourspace", &png, "grey.png", &["b-w"]);
    let (media, out) = (media(), Out::new());
    for photo in [&wide, &print, &deep, &grey] {
        out.draw(&media, photo, &PhotoEdit::none()).await.expect("drawn");
        let plain = Pixels::read(&out.full);
        out.draw(&media, photo, &edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        let near = |at, by| drawn.at(at).iter().zip(plain.at(at)).all(|(a, b)| a.abs_diff(b) <= by);
        // A JPEG blurs the colour of the pupil into the glint.
        assert!(near((240, 120), 2) && near((320, 120), 12), "skin and glint stay in {}", photo.display());
        let (was, is) = (plain.at((332, 124)), drawn.at((332, 124)));
        assert!(if photo == &grey { near((332, 124), 0) } else { is[0] < 70 && was[0] > 150 }, "{was:?}, {is:?}");
    }
}

#[tokio::test]
async fn light_and_masks_are_laid_on_what_spots_leave() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let photo = room(dir.path());
    let (window, room) = ((980, 180), (300, 180));
    let long = 1200.0;
    let at = [f64::from(room.0) / long, f64::from(room.1) / long];
    let from = [f64::from(window.0 - room.0) / long, 0.0];
    let darker = serde_json::json!([{
        "circle": { "centre": at, "radii": [0.05, 0.05], "feather": 0 }, "adjustments": { "exposure": -1 },
    }]);
    let plain = PhotoEdit { retouch: Some(vec![copied(at, 0.02, from)]), ..PhotoEdit::none() };
    let bright = PhotoEdit { adjustments: Adjustments { exposure: -0.5, ..Adjustments::default() }, ..plain.clone() };
    let masked = PhotoEdit { masks: Some(serde_json::from_value(darker).expect("masks")), ..plain.clone() };
    let local = serde_json::json!({ "clarity": 40, "evenLight": 30 });
    let local = PhotoEdit { adjustments: serde_json::from_value(local).expect("adjustments"), ..plain.clone() };
    let (media, out) = (media(), Out::new());
    let mut green = Vec::new();
    for edit in [&plain, &bright, &masked, &local] {
        out.draw(&media, &photo, edit).await.expect("drawn");
        let drawn = Pixels::read(&out.full);
        green.push((drawn.at(room)[1], drawn.at(window)[1]));
    }
    let [plain, bright, masked, local] = green[..] else { unreachable!("four edits") };
    assert!(plain.0.abs_diff(plain.1) <= 3 && bright.0.abs_diff(bright.1) <= 3, "{plain:?} {bright:?}");
    assert!(bright.0 < plain.0 - 10 && masked.0 < plain.0 - 20 && masked.1 == plain.1, "{bright:?} {masked:?}");
    assert!(local.0 > 100, "it is as bright as the window: {local:?}");
}

#[tokio::test]
async fn narrow_and_tiny_photos_have_room_for_spots() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (media, out) = (media(), Out::new());
    for (width, height, at, from) in [
        ("3000", "2", [0.5, 0.0], [0.2, 0.0]),
        ("2", "3000", [0.0, 0.5], [0.0, -0.2]),
        ("2", "1", [0.0, 0.0], [0.5, 0.0]),
    ] {
        let path = dir.path().join("photo.png");
        tool("vips", ["black", &path.display().to_string(), width, height, "--bands", "3"]);
        let spot = RetouchSpot { copies: false, ..copied(at, 0.05, from) };
        let edit = PhotoEdit { retouch: Some(vec![spot]), ..PhotoEdit::none() };
        assert!(edit.is_valid(width.parse().expect("a number"), height.parse().expect("a number")));
        out.draw(&media, &path, &edit).await.expect("drawn");
        assert_eq!(Pixels::read(&out.full).at((0, 0)), [0; 3]);
    }
}
