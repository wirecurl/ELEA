//! Edits that start from the sensor data, on a camera file and the picture of it that are made here.
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "colours from 0 to 1 and places in a small picture"
)]

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use elea_color::{Relight, Space, uncoded};
use elea_media::{
    Confine, EditedFiles, Error, Limits, Media, Named, Origin, RawProcess, Refusal, Renditions, SensorData, Start,
    Tools, Workplaces,
};
use elea_protocol::PhotoEdit;
use serde_json::{Value, json};
use tempfile::TempDir;

mod dng;
mod scene;

use scene::{LAMP, PICTURE, SUN, light, photo};

/// A place in between with nothing special.
const GROUND: (u32, u32) = (700, 1200);

struct Bench {
    dir: TempDir,
    media: Media,
    raw: PathBuf,
    picture: PathBuf,
    process: RawProcess,
}

impl Bench {
    fn new([raw_bytes, ppm]: &[Vec<u8>; 2]) -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let [raw, pixels, picture] = ["photo.dng", "photo.ppm", "photo.jpg"].map(|name| dir.path().join(name));
        std::fs::write(&raw, raw_bytes).expect("written");
        std::fs::write(&pixels, ppm).expect("written");
        vips(&pixels, &format!("{}[Q=95]", picture.display()));
        let media = Media::new(
            Tools::default(),
            Limits::for_resources(None, NonZeroUsize::MIN.saturating_add(3)),
            Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs"),
            Workplaces { copies: dir.path().to_path_buf(), drafts: dir.path().to_path_buf() },
        );
        Self { dir, media, raw, picture, process: RawProcess::Plain }
    }

    fn files(&self) -> usize {
        std::fs::read_dir(self.dir.path()).expect("listed").count()
    }

    async fn light(&self, raw: &Path, known: Option<Origin>) -> Result<(Origin, PathBuf), Error> {
        let metadata = self.media.read(&self.picture).await.expect("metadata");
        let out = self.dir.path().join("light.png");
        let origin = self.media.render_light(&self.picture, &metadata, self.process, raw, known, &out).await?;
        Ok((origin, out))
    }

    async fn draw(&self, edit: &Value, origin: Option<&Origin>) -> Pixels {
        let mut whole = serde_json::to_value(PhotoEdit::none()).expect("an edit");
        for (name, value) in edit.as_object().expect("settings") {
            whole[name] = value.clone();
        }
        let edit: PhotoEdit = serde_json::from_value(whole).expect("an edit");
        let metadata = self.media.read(&self.picture).await.expect("metadata");
        let [full, thumbnail, preview] =
            ["full.jpg", "small.jpg", "preview.jpg"].map(|name| self.dir.path().join(name));
        let data = origin.map(|origin| SensorData { raw: &self.raw, origin });
        let out = EditedFiles { full: &full, renditions: Renditions { thumbnail: &thumbnail, preview: &preview } };
        self.media
            .render_edit(&self.picture, &metadata, Start { process: self.process, data }, &edit, &Named::default(), out)
            .await
            .expect("drawn");
        Pixels::read(&full)
    }
}

fn vips(from: &Path, to: &str) {
    let copied = Command::new("vips").arg("copy").arg(from).arg(to).output().expect("these tests need vips");
    assert!(copied.status.success(), "{}", String::from_utf8_lossy(&copied.stderr));
}

#[derive(PartialEq)]
struct Pixels {
    size: (u32, u32),
    rgb: Vec<[u8; 3]>,
}

impl Pixels {
    fn read(picture: &Path) -> Self {
        let raw = picture.with_extension("v");
        vips(picture, &raw.display().to_string());
        let bytes = std::fs::read(&raw).expect("readable");
        let number = |at: usize| u32::from_ne_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
        let size = (number(4), number(8));
        let rgb = bytes[64..].as_chunks::<3>().0[..size.0 as usize * size.1 as usize].to_vec();
        Self { size, rgb }
    }

    /// The mean of the pixels around one, so that no single one of a JPEG counts.
    fn around(&self, (column, row): (u32, u32)) -> [i32; 3] {
        let mut sums = [0; 3];
        for y in row - 2..=row + 2 {
            for x in column - 2..=column + 2 {
                let pixel = self.rgb[(y * self.size.0 + x) as usize];
                sums = [0, 1, 2].map(|channel| sums[channel] + i32::from(pixel[channel]));
            }
        }
        sums.map(|sum| sum / 25)
    }
}

fn linear(channel: f64) -> f64 {
    if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
}

fn encoded(light: f64) -> f64 {
    if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

fn off(one: [i32; 3], other: [i32; 3]) -> i32 {
    one.iter().zip(other).map(|(a, b)| (a - b).abs()).max().expect("three")
}

fn plain() -> Bench {
    static PHOTO: LazyLock<[Vec<u8>; 2]> = LazyLock::new(|| photo(|_| 1.0));
    Bench::new(&PHOTO)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_light_lies_under_the_picture() {
    let bench = plain();
    let (origin, file) = bench.light(&bench.raw, None).await.expect("light");
    let first = std::fs::read(&file).expect("readable");
    let codes = Pixels::read(&file);
    assert_eq!(codes.size, PICTURE);
    let mut offs = Vec::new();
    for place in (100..1100).step_by(97).flat_map(|x| (100..1500).step_by(83).map(move |y| (x, y))) {
        let is = codes.around(place).map(|code| uncoded(f64::from(code) / 255.0));
        let mut mean = [0.0; 3];
        for (right, down) in (0..25).map(|at| (at % 5 - 2, at / 5 - 2)) {
            let light = light([f64::from(place.0) + f64::from(right), f64::from(place.1) + f64::from(down)]);
            mean = [0, 1, 2].map(|channel| mean[channel] + light[channel] / 25.0);
        }
        offs.push((0..3).map(|channel| (is[channel] / mean[channel]).log2().abs()).fold(0.0, f64::max));
    }
    offs.sort_by(f64::total_cmp);
    assert!(offs[offs.len() / 2] < 0.08 && offs[offs.len() * 95 / 100] < 0.2, "in stops: {offs:?}");

    // What was found once is kept as text, and leads to the same file.
    let kept: Origin = serde_json::from_value(serde_json::to_value(&origin).expect("kept")).expect("read again");
    let (again, file) = bench.light(&bench.raw, Some(kept)).await.expect("light");
    assert_eq!(again, origin);
    assert!(std::fs::read(&file).expect("readable") == first, "the same light makes the same file");
}

#[tokio::test(flavor = "multi_thread")]
async fn all_stays_in_its_place_when_an_edit_starts_from_the_sensor_data() {
    let bench = plain();
    let (origin, _) = bench.light(&bench.raw, None).await.expect("light");
    let circle = json!({ "centre": [0.35, 0.7], "radii": [0.1, 0.1], "feather": 0 });
    let crop = json!({ "left": 0.1, "top": 0.4, "width": 0.8, "height": 0.5 });
    let edit = |settings: Value| {
        json!({
            "crop": crop, "straighten": 2.0, "adjustments": { "contrast": 10 },
            "masks": [{ "circle": circle, "adjustments": settings }]
        })
    };
    let settings = edit(json!({ "contrast": 30, "exposure": 0.5, "process": 2 }));
    assert!(bench.draw(&settings, None).await == bench.draw(&settings, Some(&origin)).await, "no light, no change");

    let settings = edit(json!({ "exposure": -2, "process": 2 }));
    let [without, with] = [bench.draw(&settings, None).await, bench.draw(&settings, Some(&origin)).await];
    let plain = bench.draw(&edit(json!({ "contrast": 0.0 })), None).await;
    assert_eq!(without.size, with.size);
    let (mut inside, mut apart) = (0, 0);
    for ((is, was), before) in with.rgb.iter().zip(&without.rgb).zip(&plain.rgb) {
        let darker = |pixel: &[u8; 3]| i32::from(before[1]) - i32::from(pixel[1]) > 25;
        inside += u32::from(darker(was));
        apart += u32::from(before[1] > 90 && darker(is) != darker(was));
    }
    assert!(inside > 40_000, "{inside}");
    // Along the edge of the circle, nearly 1000 pixels long, a pixel or two may differ.
    assert!(apart < 1500, "{apart} of {inside}");
    let outside = (GROUND.0 - 100, 40);
    assert!(off(with.around(outside), without.around(outside)) <= 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_burnt_out_sun_gets_its_colour_back() {
    let bench = plain();
    let (origin, _) = bench.light(&bench.raw, None).await.expect("light");
    let sun = (SUN[0] as u32, SUN[1] as u32);
    let darker = json!({ "adjustments": { "exposure": -2, "process": 2 } });
    let [red, green, blue] = bench.draw(&darker, None).await.around(sun);
    assert!(red - blue < 12 && green - blue < 12, "without the light it is grey: {red} {green} {blue}");
    let [red, green, blue] = bench.draw(&darker, Some(&origin)).await.around(sun);
    assert!(red > green + 20 && green > blue + 20, "{red} {green} {blue}");
}

/// An editor has the light in 8 bits, whose steps are widest close to white.
#[tokio::test(flavor = "multi_thread")]
async fn an_editor_shows_what_is_close_to_white_as_it_is_drawn() {
    const LEAST: f64 = 0.002;
    let bench = plain();
    let (origin, file) = bench.light(&bench.raw, None).await.expect("light");
    let (picture, codes) = (Pixels::read(&bench.picture), Pixels::read(&file));
    let cooler = json!({ "adjustments": { "temperature": -60.0 } });
    let drawn = bench.draw(&cooler, Some(&origin)).await;
    let settings = serde_json::from_value(cooler["adjustments"].clone()).expect("settings");
    let change = Relight::new(origin.rendering(), Space::Srgb, &settings).expect("other light");
    let change = change.function();
    let rgb = picture.rgb.iter().zip(&codes.rgb).map(|(color, code)| {
        let change = change(code.map(|code| f64::from(code) / 255.0));
        [0, 1, 2].map(|channel| {
            let light = linear(f64::from(color[channel]) / 255.0);
            (encoded(((light + LEAST) * change[channel] - LEAST).clamp(0.0, 1.0)) * 255.0).round() as u8
        })
    });
    let edited = Pixels { size: picture.size, rgb: rgb.collect() };
    let mut offs: Vec<_> = (3..PICTURE.0 - 3)
        .step_by(5)
        .flat_map(|x| (3..PICTURE.1 - 3).step_by(5).map(move |y| (x, y)))
        .filter(|place| picture.around(*place).iter().all(|channel| *channel > 240))
        .map(|place| off(edited.around(place), drawn.around(place)))
        .collect();
    offs.sort_unstable();
    let [most, all] = [99, 100].map(|part| offs[(offs.len() - 1) * part / 100]);
    assert!(offs.len() > 2000 && most <= 1 && all <= 3, "{} places, {most} and {all}", offs.len());
}

/// Its curve comes from the photo itself and not from a camera.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_that_was_developed_here_follows_from_the_data_as_well() {
    let mut bench = plain();
    (bench.picture, bench.process) = (bench.raw.clone(), RawProcess::Developed);
    let (origin, _) = bench.light(&bench.raw, None).await.expect("light");
    let sun = (SUN[0] as u32, SUN[1] as u32);

    let warm = json!({ "adjustments": { "temperature": 20.0, "process": 2 } });
    let (from_picture, from_data) = (bench.draw(&warm, None).await, bench.draw(&warm, Some(&origin)).await);
    let [one, other] = [&from_picture, &from_data].map(|drawn| drawn.around(GROUND));
    assert!(from_picture.size == from_data.size && off(one, other) <= 6, "{one:?} {other:?}");

    let dark = json!({ "adjustments": { "exposure": -2.0, "process": 2 } });
    let [red, green, blue] = bench.draw(&dark, None).await.around(sun);
    assert!((red - blue).abs() < 6, "burnt out: {red} {green} {blue}");
    let [red, green, blue] = bench.draw(&dark, Some(&origin)).await.around(sun);
    assert!(red - blue > 15, "{red} {green} {blue}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spot_takes_away_the_light_with_what_it_covers() {
    let bench = plain();
    let (origin, _) = bench.light(&bench.raw, None).await.expect("light");
    let lamp = (LAMP[0] as u32, LAMP[1] as u32);
    let side = f64::from(PICTURE.1);
    let from = [0.05, 0.02];
    let other = (lamp.0 + (from[0] * side) as u32, lamp.1 + (from[1] * side) as u32);
    let adjustments = json!({ "exposure": -1.5, "temperature": 60, "process": 2 });
    let spot =
        json!({ "radius": 0.02, "copies": true, "pieces": [{ "points": [LAMP.map(|at| at / side)], "from": from }] });
    let lit = bench.draw(&json!({ "adjustments": adjustments }), Some(&origin)).await;
    let healed = bench.draw(&json!({ "adjustments": adjustments, "retouch": [spot] }), Some(&origin)).await;
    assert!(off(lit.around(lamp), lit.around(other)) > 40, "{:?}", lit.around(lamp));
    assert!(off(healed.around(lamp), lit.around(other)) <= 6, "{:?} {:?}", healed.around(lamp), lit.around(other));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_that_does_not_follow_from_the_data_is_left_alone() {
    // A phone brightens what is dark, here one half of the photo.
    let phone = Bench::new(&photo(|[x, _]| 1.0 + 0.8 / (1.0 + ((x - 580.0) / 20.0).exp())));
    phone.media.read(&phone.picture).await.expect("metadata");
    let before = phone.files();
    let refused = phone.light(&phone.raw, None).await;
    assert!(matches!(refused, Err(Error::Undeveloped(Refusal::Unlike))), "{refused:?}");

    let other = phone.dir.path().join("other.dng");
    let grey: Vec<u8> =
        (0..640 * 480_u32).flat_map(|at| ((at % 640 * 50 + at / 640 * 20) as u16).to_le_bytes()).collect();
    std::fs::write(&other, dng::dng(640, 480, 6, Some(&grey), None)).expect("written");
    let refused = phone.light(&other, None).await;
    assert!(matches!(refused, Err(Error::Undeveloped(Refusal::Unlike))), "{refused:?}");

    std::fs::write(&other, dng::dng(640, 480, 1, None, Some(&[0xff, 0xd8, 0xff, 0xd9]))).expect("written");
    let refused = phone.light(&other, None).await;
    assert!(matches!(refused, Err(Error::Undeveloped(Refusal::Unsupported))), "{refused:?}");
    assert_eq!(phone.files(), before + 1, "nothing is left but the other file");
}
