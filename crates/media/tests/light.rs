//! Edits that start from the sensor data, on a camera file and the picture of it that are made here. The sensor lies on
//! its side, and the camera straightened and cut its picture.
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "colours from 0 to 1 and places in a small picture"
)]

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use elea_color::uncoded;
use elea_media::{
    Confine, EditedFiles, Error, Limits, Media, Origin, RawProcess, Refusal, Renditions, SensorData, Start, Tools,
    Workplaces,
};
use elea_protocol::PhotoEdit;
use serde_json::{Value, json};
use tempfile::TempDir;

mod dng;

type Rgb = [f64; 3];

const SENSOR: (u16, u16) = (1600, 1200);
const PICTURE: (u32, u32) = (1160, 1560);
/// From the light of a camera that sees XYZ to linear sRGB, white to white.
const CAMERA: [Rgb; 3] = [[2.69, -1.28, -0.41], [-1.02, 1.98, 0.04], [0.06, -0.22, 1.16]];
/// The middle of the sun in the picture and the light it has. It burns out far around it.
const SUN: [f64; 2] = [800.0, 400.0];
const SUNLIGHT: Rgb = [2.17, 2.0, 1.12];
/// The middle of a small lamp of the same light, for a spot to take away.
const LAMP: [f64; 2] = [300.0, 1200.0];
/// A place in between with nothing special.
const GROUND: (u32, u32) = (700, 1200);

/// Numbers from 0 to 1 that change from place to place, over about `size` pixels.
fn blob([x, y]: [f64; 2], size: f64) -> f64 {
    let (column, row) = ((x / size).floor(), (y / size).floor());
    let corner = |right: f64, low: f64| {
        let number = (column + right) * 127.1 + (row + low) * 311.7 + size;
        (number.sin() * 43_758.545_3).rem_euclid(1.0)
    };
    let [along, down] = [x / size - column, y / size - row].map(|part| part * part * (3.0 - 2.0 * part));
    let row = |low: f64| corner(0.0, low) * (1.0 - along) + corner(1.0, low) * along;
    row(0.0) * (1.0 - down) + row(1.0) * down
}

/// The light at a place of the picture, in its pixels, whether or not the sensor holds it.
fn light([x, y]: [f64; 2]) -> Rgb {
    let level = [7.0, 23.0, 61.0].map(|size| blob([x + 5000.0, y + 5000.0], size)).iter().sum::<f64>() / 3.0;
    let level = 2_f64.powf(7.0 * level - 6.5);
    let glow = |[column, row]: [f64; 2], size: f64| (-((x - column).powi(2) + (y - row).powi(2)) / (size * size)).exp();
    let bright = 1.5 * glow(SUN, 160.0) + 0.8 * glow(LAMP, 9.0).min(0.5);
    let channel =
        |index: usize, apart: f64| level * (0.88 + 0.24 * blob([x + apart, y], 90.0)) + bright * SUNLIGHT[index];
    [channel(0, 900.0), channel(1, 1800.0), channel(2, 2700.0)]
}

/// Where the sensor has what a place of the picture shows.
fn straightened([x, y]: [f64; 2]) -> [f64; 2] {
    let [right, down] = [(x - 579.5) / 780.0, (y - 779.5) / 780.0];
    let scale = 0.96 + 0.03 * (right * right + down * down);
    // What is right on the picture is up on the sensor.
    [(down * scale) * 800.0 + 799.5, 599.5 - (right * scale) * 800.0]
}

/// The place of the picture that a pixel of the sensor is shown at.
fn shown_at([column, row]: [f64; 2]) -> [f64; 2] {
    let mut place = [580.0, 780.0];
    for _ in 0..12 {
        let there = straightened(place);
        place = [place[0] - (row - there[1]) / 0.96, place[1] + (column - there[0]) / 0.96];
    }
    place
}

/// The curve of the camera, encoded.
fn curve(light: f64) -> f64 {
    let light = light.clamp(0.0, 1.0).powf(0.45);
    light * light * (3.0 - 2.0 * light) * 0.5 + light * 0.5
}

struct Bench {
    dir: TempDir,
    media: Media,
    raw: PathBuf,
    picture: PathBuf,
}

/// The camera file and the pixels of the picture. `brightened` tells by how much the camera made a place brighter.
fn photo(brightened: impl Fn([f64; 2]) -> f64) -> [Vec<u8>; 2] {
    let mut sensor = Vec::new();
    for row in 0..SENSOR.1 {
        for column in 0..SENSOR.0 {
            let light = light(shown_at([column, row].map(f64::from)));
            sensor.extend(light.map(|light| (light.min(1.0) * 65_535.0) as u16).iter().flat_map(|v| v.to_le_bytes()));
        }
    }
    let mut ppm = format!("P6\n{} {}\n255\n", PICTURE.0, PICTURE.1).into_bytes();
    for row in 0..PICTURE.1 {
        for column in 0..PICTURE.0 {
            let place = [column, row].map(f64::from);
            // The camera sees no more than its sensor.
            let light = light(place).map(|light| light.min(1.0) * brightened(place));
            let color = CAMERA.map(|row| curve(row.iter().zip(light).map(|(part, light)| part * light).sum()));
            ppm.extend(color.map(|channel| (channel * 255.0).round() as u8));
        }
    }
    let sensor = dng::Sensor { channels: 3, filters: &[], ..dng::Sensor::bayer(&sensor) };
    [dng::dng_of([SENSOR.0, SENSOR.1], 6, Some(sensor), None), ppm]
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
        Self { dir, media, raw, picture }
    }

    fn files(&self) -> usize {
        std::fs::read_dir(self.dir.path()).expect("listed").count()
    }

    async fn light(&self, raw: &Path, known: Option<Origin>) -> Result<(Origin, PathBuf), Error> {
        let metadata = self.media.read(&self.picture).await.expect("metadata");
        let out = self.dir.path().join("light.jpg");
        let origin = self.media.render_light(&self.picture, &metadata, RawProcess::Plain, raw, known, &out).await?;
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
            .render_edit(&self.picture, &metadata, Start { process: RawProcess::Plain, data }, &edit, None, out)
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
