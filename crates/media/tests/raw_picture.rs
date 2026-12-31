//! RAWs whose camera put only a small JPEG into the file or none. The tools must be installed; a missing one fails the tests.

use std::num::NonZeroUsize;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use elea_media::{
    Confine, EditedFiles, Limits, Media, Named, PhotoCopy, PhotoSource, RawProcess, Renditions, Start, Tools,
    Workplaces,
};
use elea_protocol::PhotoEdit;
use tempfile::TempDir;

mod dng;

use dng::{Sensor, dng, dng_of};

const WIDTH: u16 = 480;
const HEIGHT: u16 = 320;

fn media() -> Media {
    let confine = Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs");
    let workplaces = Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() };
    Media::new(Tools::default(), Limits::for_resources(None, NonZeroUsize::MIN), confine, workplaces)
}

fn vips(args: &[&str]) {
    let output = Command::new("vips").args(args).output().expect("vips runs");
    assert!(output.status.success(), "vips {args:?} failed: {}", String::from_utf8_lossy(&output.stderr));
}

fn text(path: &Path) -> &str {
    path.to_str().expect("a plain path")
}

/// How much light falls on a place, both from 0 to 1: every tone across, in weak stripes.
fn light(x: f64, y: f64) -> f64 {
    ((x - 1.0) * 7.0).exp2() * if (y * 8.0).fract() < 0.5 { 1.0 } else { 0.8 }
}

/// What the camera shows of light, far brighter than it is.
fn shown(light: f64) -> f64 {
    1.0 - (1.0 - light).powi(4)
}

/// The number of a channel of 8 bits for linear light.
fn level(light: f64) -> u8 {
    let shown = if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "light is from 0 to 1")]
    let level = (shown.clamp(0.0, 1.0) * 255.0).round() as u8;
    level
}

/// What the sensor saw.
fn sensor(light: impl Fn(f64, f64) -> f64) -> Vec<u8> {
    let place = |at: u16, side: u16| (f64::from(at) + 0.5) / f64::from(side);
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "light is from 0 to 1")]
    let sample = |x: u16, y: u16| (light(place(x, WIDTH), place(y, HEIGHT)) * 65535.0) as u16;
    (0..HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| (x, y))).flat_map(|(x, y)| sample(x, y).to_le_bytes()).collect()
}

/// The JPEG a camera made of the same scene, half as wide and high.
fn jpeg(dir: &Path, color: impl Fn(f64, f64) -> [f64; 3]) -> Vec<u8> {
    let (width, height) = (u32::from(WIDTH / 2), u32::from(HEIGHT / 2));
    let mut ppm = format!("P6\n{width} {height}\n255\n").into_bytes();
    for y in 0..height {
        for x in 0..width {
            let place = |at: u32, side: u32| (f64::from(at) + 0.5) / f64::from(side);
            ppm.extend(color(place(x, width), place(y, height)).map(level));
        }
    }
    let (source, jpeg) = (dir.join("camera.ppm"), dir.join("camera.jpg"));
    std::fs::write(&source, ppm).expect("writable");
    vips(&["jpegsave", text(&source), text(&jpeg), "--Q=95"]);
    std::fs::read(&jpeg).expect("made")
}

/// The scene as the camera shows it, with some colour in it.
fn colored(x: f64, y: f64) -> [f64; 3] {
    let shown = shown(light(x, y));
    [shown, shown * 0.97, shown * 0.9]
}

struct Pixels {
    width: usize,
    data: Vec<u8>,
}

impl Pixels {
    fn read(path: &Path) -> Self {
        let raw = path.with_extension("ppm");
        vips(&["copy", text(path), &format!("{}[keep=none]", text(&raw))]);
        let bytes = std::fs::read(&raw).expect("made");
        std::fs::remove_file(&raw).expect("removed");
        let lines: Vec<_> = bytes.split(|byte| *byte == b'\n').filter(|line| !line.starts_with(b"#")).take(2).collect();
        assert_eq!(lines[0], b"P6");
        let sides: Vec<usize> = String::from_utf8_lossy(lines[1]).split(' ').flat_map(str::parse).collect();
        let [width, height] = sides[..] else { panic!("no size") };
        Self { width, data: bytes[bytes.len() - 3 * width * height..].to_vec() }
    }

    /// The mean of green around a place, from 0 to 1 across and down.
    fn green(&self, x: f64, y: f64) -> f64 {
        let height = self.data.len() / 3 / self.width;
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place in a small picture")]
        #[expect(clippy::cast_precision_loss, reason = "a small picture")]
        let [column, row] = [(x, self.width), (y, height)].map(|(at, side)| (at * side as f64) as usize);
        let around = (row - 2..=row + 2).flat_map(|row| (column - 2..=column + 2).map(move |column| (column, row)));
        around.map(|(column, row)| f64::from(self.data[3 * (row * self.width + column) + 1])).sum::<f64>() / 25.0
    }

    /// The mean difference of all channels.
    fn off(&self, other: &Self) -> f64 {
        assert_eq!((self.width, self.data.len()), (other.width, other.data.len()));
        let sum: u32 = self.data.iter().zip(&other.data).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
        f64::from(sum) / f64::from(u32::try_from(self.data.len()).expect("small"))
    }
}

/// All that is ever made of a RAW, in full size.
struct Drawn {
    process: RawProcess,
    preview: Pixels,
    alone: Pixels,
    unedited: Pixels,
    edited: Pixels,
    copy: Pixels,
}

impl Drawn {
    async fn of(media: &Media, raw: &Path, process: RawProcess) -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = |name: &str| dir.path().join(name);
        let metadata = media.read(raw).await.expect("readable");
        assert!(metadata.parsed.camera_raw);
        let (thumbnail, preview) = (path("thumbnail.jpg"), path("preview.jpg"));
        let out = Renditions { thumbnail: &thumbnail, preview: &preview };
        let process = media.render_image(raw, &metadata, process, out).await.expect("rendered").raw;
        let alone = path("alone.jpg");
        media.render_preview(raw, &metadata, process, &alone).await.expect("rendered");
        let unedited = path("unedited.jpg");
        media.render_unedited(raw, &metadata, process, &unedited).await.expect("made");
        let edited = path("edited.jpg");
        let (small, large) = (path("edited-thumbnail.jpg"), path("edited-preview.jpg"));
        let files = EditedFiles { full: &edited, renditions: Renditions { thumbnail: &small, preview: &large } };
        media
            .render_edit(raw, &metadata, Start { process, data: None }, &PhotoEdit::none(), &Named::default(), files)
            .await
            .expect("drawn");
        let copy = path("copy.jpg");
        let source = PhotoSource::Original { path: raw, metadata: &metadata, raw: process };
        media.copy_photo(source, PhotoCopy::default(), &copy).await.expect("copied");
        let wide = path("wide.jpg");
        assert!(!media.render_wide_preview(raw, &metadata, process, &wide).await.expect("made"), "it is in sRGB");
        let [preview, alone, unedited, edited, copy] =
            [preview, alone, unedited, edited, copy].map(|path| Pixels::read(&path));
        Self { process, preview, alone, unedited, edited, copy }
    }

    /// What an editor begins with is what the server draws, whichever way it goes.
    fn agree(&self, case: &str) {
        // Up to what JPEGs of another quality lose.
        for (name, other) in
            [("alone", &self.alone), ("unedited", &self.unedited), ("edited", &self.edited), ("copy", &self.copy)]
        {
            let off = self.preview.off(other);
            assert!(off < 1.5, "{case}: {name} is off by {off}");
        }
    }
}

fn stored(dir: &TempDir, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join("raw");
    std::fs::write(&path, bytes).expect("written");
    path
}

#[tokio::test]
async fn a_raw_looks_as_its_small_jpeg_does() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    for orientation in [1, 6] {
        let camera = jpeg(dir.path(), colored);
        let raw = stored(&dir, &dng(WIDTH, HEIGHT, orientation, Some(&sensor(light)), Some(&camera)));
        let metadata = media.read(&raw).await.expect("readable");
        assert!(media.needs_developing(&raw, &metadata).await.expect("read"));
        let (plain, developed) =
            (Drawn::of(&media, &raw, RawProcess::Plain).await, Drawn::of(&media, &raw, RawProcess::Developed).await);
        plain.agree("plain");
        developed.agree("as the camera");
        assert_eq!((plain.process, developed.process), (RawProcess::Plain, RawProcess::Developed));
        for x in [0.2, 0.4, 0.6, 0.8] {
            let there = |drawn: &Drawn| {
                let picture = &drawn.preview;
                // Turned clockwise, what was on the left is on top.
                if orientation == 6 { picture.green(1.0 - 0.28, x) } else { picture.green(x, 0.28) }
            };
            let wanted = f64::from(level(shown(light(x, 0.28)) * 0.97));
            assert!((there(&developed) - wanted).abs() < 6.0, "{x}: {} for {wanted}", there(&developed));
            assert!(there(&plain) < wanted - 20.0, "{x}: {} for {wanted}", there(&plain));
        }
    }
}

#[tokio::test]
async fn a_raw_is_turned_as_it_is_to_be_shown() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    // Each corner has a brightness of its own.
    let light = |x: f64, y: f64| (0.03 + 0.09 * x) * (1.0 + 5.0 * y);
    let camera = jpeg(dir.path(), |x, y| [shown(light(x, y)), shown(light(x, y)) * 0.97, shown(light(x, y)) * 0.9]);
    let (dark, bright) = (level(shown(light(0.1, 0.1)) * 0.97), level(shown(light(0.9, 0.9)) * 0.97));
    let corners = [(0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)];
    // Where the dark and the bright corner of the sensor are shown.
    for (orientation, places) in
        [(1, [0, 3]), (2, [1, 2]), (3, [3, 0]), (4, [2, 1]), (5, [0, 3]), (6, [1, 2]), (7, [3, 0]), (8, [2, 1])]
    {
        let raw = stored(&dir, &dng(WIDTH, HEIGHT, orientation, Some(&sensor(light)), Some(&camera)));
        let drawn = Drawn::of(&media, &raw, RawProcess::Developed).await;
        drawn.agree("turned");
        let (width, height) = (drawn.preview.width, drawn.preview.data.len() / 3 / drawn.preview.width);
        assert_eq!(width > height, orientation < 5, "{orientation}");
        for (place, expected) in places.into_iter().zip([dark, bright]) {
            let (x, y) = corners[place];
            let found = drawn.preview.green(x, y);
            assert!((found - f64::from(expected)).abs() < 8.0, "{orientation}: {found} for {expected}");
        }
        // The way to the other two tells a turn from a mirror.
        let [across, down] = [corners[places[0] ^ 1], corners[places[0] ^ 2]].map(|(x, y)| drawn.preview.green(x, y));
        assert_eq!(across < down, orientation < 5, "{orientation}: {across} across, {down} down");
    }
}

#[tokio::test]
async fn a_sky_the_sensor_could_not_hold_is_white() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    // Twice as bright as what is full first.
    let light = |x: f64, y: f64| if y < 0.3 { 2.0 } else { light(x, y) };
    let camera = jpeg(dir.path(), |x, y| if y < 0.3 { [1.0; 3] } else { colored(x, y) });
    let white = [6, 10, 7];
    let filters = [0_usize, 1, 1, 2];
    let place = |at: u16, side: u16| (f64::from(at) + 0.5) / f64::from(side);
    let values: Vec<u8> = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let seen = f64::from(white[filters[usize::from(y % 2 * 2 + x % 2)]]) / 10.0;
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "light is from 0 to 1")]
            let value = ((light(place(x, WIDTH), place(y, HEIGHT)) * seen).min(1.0) * 65535.0) as u16;
            value.to_le_bytes()
        })
        .collect();
    let raw =
        stored(&dir, &dng_of([WIDTH, HEIGHT], 1, Some(Sensor { white, ..Sensor::bayer(&values) }), Some(&camera)));
    let drawn = Drawn::of(&media, &raw, RawProcess::Developed).await;
    assert_eq!(drawn.process, RawProcess::Developed);
    drawn.agree("a bright sky");
    let row = drawn.preview.width * 3;
    for pixel in drawn.preview.data[row * 20..row * 60].as_chunks::<3>().0 {
        assert!(pixel.iter().all(|channel| *channel >= 252), "{pixel:?}");
    }
    let grey = &drawn.preview.data[row * 200..row * 201];
    let off =
        grey.as_chunks::<3>().0.iter().map(|[red, green, blue]| red.abs_diff(*green).max(green.abs_diff(*blue))).max();
    assert!(off.is_some_and(|off| off <= 4), "grey stays grey: {off:?}");
}

/// Such a picture does not tell the curve. Whether it does is found out for each picture that is made of the RAW, and has
/// to come out the same for all.
#[tokio::test]
async fn pictures_of_a_raw_agree_where_its_jpeg_does_not_tell_the_curve() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let grey = |x: f64, y: f64| [shown(light(x, y)); 3];
    // Of tones that lie as close together as makes just enough points for a curve, too few, and some more.
    let narrow = |stops: f64| move |x: f64, y: f64| 0.1 * ((light(x, y).log2() / 7.0) * stops).exp2();
    let mut cases = vec![("black and white".to_owned(), sensor(light), jpeg(dir.path(), grey))];
    for stops in [0.3, 0.45, 0.5, 0.6] {
        let light = narrow(stops);
        let camera = jpeg(dir.path(), |x, y| [shown(light(x, y)), shown(light(x, y)) * 0.9, shown(light(x, y)) * 0.8]);
        cases.push((format!("{stops} stops"), sensor(light), camera));
    }
    for (case, sensor, camera) in cases {
        let raw = stored(&dir, &dng(WIDTH, HEIGHT, 1, Some(&sensor), Some(&camera)));
        Drawn::of(&media, &raw, RawProcess::Developed).await.agree(&case);
    }
}

#[tokio::test]
async fn a_raw_without_a_readable_jpeg_is_as_bright_as_leaves_a_hundredth_white() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let whole = jpeg(dir.path(), colored);
    // Its picture is coded in a way no JPEG decoder reads.
    let place = whole.windows(2).position(|bytes| bytes == [0xff, 0xc0]).expect("a frame");
    let mut lossless = whole.clone();
    lossless[place + 1] = 0xc3;
    // An eighth of the light the sensor could hold.
    let sensor = sensor(|x, y| light(x, y) / 8.0);
    for (case, camera) in [("no JPEG", None), ("an unreadable one", Some(&lossless))] {
        let raw = stored(&dir, &dng(WIDTH, HEIGHT, 1, Some(&sensor), camera.map(Vec::as_slice)));
        let metadata = media.read(&raw).await.expect("readable");
        assert!(media.needs_developing(&raw, &metadata).await.expect("read"), "{case}");
        let drawn = Drawn::of(&media, &raw, RawProcess::Developed).await;
        assert_eq!(drawn.process, RawProcess::Developed, "{case}");
        drawn.agree(case);
        for x in [0.2, 0.5, 0.8] {
            // The brightest hundredth begins at the last fiftieth across, as only every other stripe is that bright.
            let wanted = f64::from(level(light(x, 0.03) / light(0.98, 0.03)));
            let found = drawn.preview.green(x, 0.03);
            assert!((found - wanted).abs() < 3.0, "{case}, {x}: {found} for {wanted}");
        }
    }
    // One that ends early shows what there is of it.
    let raw = stored(&dir, &dng(WIDTH, HEIGHT, 1, Some(&sensor), Some(&whole[..whole.len() * 3 / 4])));
    let metadata = media.read(&raw).await.expect("readable");
    assert!(media.needs_developing(&raw, &metadata).await.expect("read"));
    Drawn::of(&media, &raw, RawProcess::Developed).await.agree("a JPEG that ends early");
}

#[tokio::test]
async fn a_raw_with_nothing_to_go_by_is_neither_darker_nor_bright_noise() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let drawn = async |[width, height]: [u16; 2], value: &dyn Fn(u32) -> u16, process: RawProcess| {
        let values: Vec<u8> =
            (0..u32::from(width) * u32::from(height)).flat_map(|at| value(at).to_le_bytes()).collect();
        let raw = stored(&dir, &dng(width, height, 1, Some(&values), None));
        let drawn = Drawn::of(&media, &raw, process).await;
        assert_eq!(drawn.process, process);
        drawn
    };
    let agreed = async |case: &str, size: [u16; 2], value: &dyn Fn(u32) -> u16| {
        let drawn = drawn(size, value, RawProcess::Developed).await;
        drawn.agree(case);
        drawn.preview
    };
    let mean = |pixels: &Pixels| {
        let sum: u32 = pixels.data.iter().map(|value| u32::from(*value)).sum();
        f64::from(sum) / f64::from(u32::try_from(pixels.data.len()).expect("small"))
    };
    let whole = [WIDTH, HEIGHT];

    let black = agreed("black", whole, &|_| 0).await;
    assert!(black.data.iter().all(|value| *value == 0));
    let hot = agreed("hot pixels", whole, &|at| if at % 9973 == 0 { u16::MAX } else { 0 }).await;
    assert!(mean(&hot) < 1.0, "{}", mean(&hot));
    let white = agreed("white", whole, &|_| u16::MAX).await;
    assert!(white.data.iter().all(|value| *value >= 254));
    let tiny = agreed("tiny", [32, 24], &|_| 6554).await;
    assert!(tiny.data.iter().all(|value| *value >= 254), "all of it is the brightest there is");

    // As sensors have it with the lens covered: with little and with much amplification.
    for most in [40, 200, 1000] {
        let noise = |at: u32| u16::try_from(at.wrapping_mul(2_654_435_761) >> 8 & 0xffff).expect("16 bits") % most;
        let (today, developed) =
            (drawn(whole, &noise, RawProcess::Plain).await, drawn(whole, &noise, RawProcess::Developed).await);
        let [before, preview, edited] = [&today.preview, &developed.preview, &developed.edited].map(mean);
        assert!(preview <= before, "{most}: {preview} after {before}");
        // Each JPEG keeps noise in another way, but not its light.
        assert!((preview - edited).abs() < 1.0, "{most}: {preview} and {edited}");
    }
}

#[tokio::test]
async fn a_raw_that_cannot_be_developed_stays_as_it_was() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let raw = dng(WIDTH, HEIGHT, 1, Some(&sensor(light)), Some(&jpeg(dir.path(), colored)));
    let whole = stored(&dir, &raw);
    let refusing = Media::new(
        Tools { raw: refusing(dir.path()), ..Tools::default() },
        media.limits(),
        Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs"),
        Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() },
    );
    let plain = Drawn::of(&media, &whole, RawProcess::Plain).await;
    let developed = Drawn::of(&refusing, &whole, RawProcess::Developed).await;
    assert_eq!(developed.process, RawProcess::Plain);
    assert!(plain.preview.data == developed.preview.data && plain.edited.data == developed.edited.data);
    let bare = stored(&dir, &dng(WIDTH, HEIGHT, 1, Some(&sensor(light)), None));
    assert_eq!(Drawn::of(&refusing, &bare, RawProcess::Developed).await.process, RawProcess::Plain);
}

/// A decoder that knows no camera.
fn refusing(dir: &Path) -> PathBuf {
    let path = dir.join("refusing");
    std::fs::write(&path, "#!/bin/sh\necho '{\"refused\":\"unsupported\"}'\n").expect("written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("executable");
    path
}

#[tokio::test]
async fn a_raw_with_a_large_jpeg_shows_that() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let media = media();
    let camera = jpeg(dir.path(), colored);
    let small = dir.path().join("camera.jpg");
    let large = dir.path().join("large.jpg");
    vips(&["resize", text(&small), text(&large), "2"]);
    let raw =
        stored(&dir, &dng(WIDTH, HEIGHT, 1, Some(&sensor(light)), Some(&std::fs::read(&large).expect("readable"))));
    let metadata = media.read(&raw).await.expect("readable");
    assert!(!media.needs_developing(&raw, &metadata).await.expect("read"));
    let (plain, developed) =
        (Drawn::of(&media, &raw, RawProcess::Plain).await, Drawn::of(&media, &raw, RawProcess::Developed).await);
    assert!(plain.preview.data == developed.preview.data && !camera.is_empty());
    assert_eq!(developed.process, RawProcess::Plain);
}
