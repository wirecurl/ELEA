//! Runs `elea-raw`, which `mise run raw:decoder` builds, against camera files made here and, when asked, real ones.

use std::fmt::Write as _;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use elea_media::{Confine, Developed, Error, Limits, Media, Orientation, Refusal, Scale, Tools, Workplaces};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

mod dng;

use dng::{Sensor, dng, dng_of};

/// The colours of a square of the sensors of Fujifilm.
const X_TRANS: [u8; 36] =
    [1, 1, 0, 1, 1, 2, 1, 1, 2, 1, 1, 0, 2, 0, 1, 0, 2, 1, 1, 1, 2, 1, 1, 0, 1, 1, 0, 1, 1, 2, 0, 2, 1, 2, 0, 1];
const BAYER: [u8; 4] = [0, 1, 1, 2];
/// Three strips, so there are two seams.
const TALL: u16 = 2 * 1488 + 700;
/// What is left behind the second strip is too little for `LibRaw`'s treatment of X-Trans.
const LESS_TALL: u16 = 2 * 1488 + 320;
/// It takes no narrower ones either.
const WIDE: u16 = 516;

fn media(dir: &Path) -> Media {
    Media::new(
        Tools::default(),
        Limits::for_resources(None, NonZeroUsize::MIN.saturating_add(7)),
        Confine::new(env!("CARGO_BIN_EXE_elea-confine").into()).expect("the helper runs"),
        Workplaces { copies: dir.to_path_buf(), drafts: dir.to_path_buf() },
    )
}

struct Bench {
    dir: TempDir,
    media: Media,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let media = media(dir.path());
        Self { dir, media }
    }

    fn picture(&self) -> PathBuf {
        self.dir.path().join("picture.v")
    }

    async fn develop(&self, file: &[u8], scale: Scale) -> Result<(Developed, Vec<[u16; 3]>), Error> {
        let raw = self.dir.path().join("photo");
        std::fs::write(&raw, file).expect("written");
        let developed = self.media.develop(&raw, scale, &self.picture()).await?;
        let picture = std::fs::read(self.picture()).expect("readable");
        let (values, _) = picture[64..].as_chunks::<2>();
        let values: Vec<_> = values.iter().map(|value| u16::from_ne_bytes(*value)).collect();
        assert_eq!(values.len(), 3 * developed.width as usize * developed.height as usize);
        Ok((developed, values.as_chunks::<3>().0.to_vec()))
    }

    /// Nothing is left of a photo that is not developed.
    async fn refuses(&self, file: &[u8], expected: Refusal, what: &str) {
        for scale in [Scale::Full, Scale::Half] {
            let result = self.develop(file, scale).await.map(|(developed, _)| developed);
            assert!(matches!(result, Err(Error::Undeveloped(refusal)) if refusal == expected), "{what}: {result:?}");
            let left: Vec<_> = std::fs::read_dir(self.dir.path()).expect("listed").flatten().collect();
            assert_eq!(left.len(), 1, "{what}: {left:?}");
        }
    }
}

fn samples(width: u16, height: u16, value: impl Fn(u16, u16) -> u16) -> Vec<u8> {
    (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| value(x, y).to_le_bytes()).collect()
}

#[tokio::test]
async fn a_photo_of_several_strips_has_every_row_once() {
    let bench = Bench::new();
    let sensors = [("Bayer", 1, &BAYER[..]), ("X-Trans", 1, &X_TRANS), ("grey", 1, &[])];
    for (height, (sensor, channels, filters)) in
        [TALL, LESS_TALL].into_iter().flat_map(|height| sensors.map(|sensor| (height, sensor)))
    {
        let row = |y: u16| 1000 + y * 11;
        let values = samples(WIDE, height, |_, y| row(y));
        let sensor_data = Sensor { channels, filters, ..Sensor::bayer(&values) };
        let file = dng_of([WIDE, height], 1, Some(sensor_data), None);
        for (scale, side) in [(Scale::Full, 1), (Scale::Half, 2)] {
            let (developed, pixels) = bench.develop(&file, scale).await.expect("developed");
            assert_eq!((developed.width, developed.height), (u32::from(WIDE / side), u32::from(height / side)));
            for (y, pixels) in (0..height / side).zip(pixels.chunks(usize::from(WIDE / side))) {
                // At the edge of the photo there are no neighbours to work out a colour from.
                if (4..height / side - 4).contains(&y) {
                    let middle = pixels[pixels.len() / 2];
                    let close = |value: &u16| value.abs_diff(row(y * side)) <= 11 * side;
                    assert!(middle.iter().all(close), "{sensor}, {scale:?}, row {y} of {height}: {middle:?}");
                }
            }
        }
    }
}

#[tokio::test]
async fn the_colours_are_those_of_the_sensor() {
    let bench = Bench::new();
    let file = |channels, filters: &[u8], values: &[u8]| {
        dng_of([WIDE, WIDE], 1, Some(Sensor { channels, filters, ..Sensor::bayer(values) }), None)
    };
    let filtered = |side: u16, filters: &'static [u8]| {
        samples(WIDE, WIDE, move |x, y| 10_000 * (1 + u16::from(filters[usize::from(y % side * side + x % side)])))
    };
    let linear = [10_000_u16, 20_000, 30_000].map(u16::to_le_bytes).concat().repeat(usize::from(WIDE).pow(2));
    let files = [
        ("Bayer", file(1, &BAYER, &filtered(2, &BAYER))),
        ("X-Trans", file(1, &X_TRANS, &filtered(6, &X_TRANS))),
        ("three layers", file(3, &[], &linear)),
    ];
    for (sensor, file) in files {
        for scale in [Scale::Full, Scale::Half] {
            let (developed, pixels) = bench.develop(&file, scale).await.expect("developed");
            assert_eq!(developed.full, [1.0; 3]);
            // The camera of the file sees XYZ. White stays white, and its red is more than any screen's.
            let white = developed.matrix.map(|row| row.iter().sum::<f32>());
            assert!(white.iter().all(|sum| (sum - 1.0).abs() < 1e-3), "{:?}", developed.matrix);
            assert!(developed.matrix[0][0] > 2.0, "{:?}", developed.matrix);
            let middle = pixels[pixels.len() / 2 + developed.width as usize / 2];
            let is_right = middle.iter().zip([10_000, 20_000, 30_000]).all(|(value, right)| value.abs_diff(right) <= 1);
            assert!(is_right, "{sensor}, {scale:?}: {middle:?}");
        }
    }
}

#[tokio::test]
async fn the_orientation_is_told_and_the_picture_stays_as_it_lies() {
    let bench = Bench::new();
    let image = samples(64, 32, |x, _| 1000 + x * 100);
    for orientation in 1..=8 {
        let (developed, pixels) =
            bench.develop(&dng(64, 32, orientation, Some(&image), None), Scale::Full).await.expect("developed");
        assert_eq!(Some(developed.orientation), Orientation::from_exif(orientation.into()));
        assert_eq!((developed.width, developed.height), (64, 32));
        assert!(pixels[16 * 64 + 8][1] < pixels[16 * 64 + 56][1]);
    }
}

#[tokio::test]
async fn a_sensor_that_is_full_below_what_the_file_says_is_full_there() {
    let bench = Bench::new();
    // In the last of the strips, yet it counts for all.
    let image = samples(48, TALL, |_, y| if y > TALL - 20 { 60_000 } else { 30_000 });
    let (_, pixels) = bench.develop(&dng(48, TALL, 1, Some(&image), None), Scale::Full).await.expect("developed");
    let (first, last) = (pixels[48 * 100 + 24], pixels[pixels.len() - 48 * 8 + 24]);
    assert!(first.iter().all(|value| value.abs_diff(32_768) <= 4), "{first:?}");
    assert!(last.iter().all(|value| *value >= 65_534), "{last:?}");
}

#[tokio::test]
async fn what_cannot_be_read_is_refused() {
    let bench = Bench::new();
    let image = samples(640, 480, |x, y| x * 50 + y * 20);
    let whole = dng(640, 480, 1, Some(&image), None);
    bench.refuses(b"", Refusal::Damaged, "nothing").await;
    bench.refuses(&b"not a photo. ".repeat(5000), Refusal::Unsupported, "a text").await;
    bench
        .refuses(&dng(640, 480, 1, None, Some(&[0xff, 0xd8, 0xff, 0xd9])), Refusal::Unsupported, "no sensor data")
        .await;
    for part in [2, 3] {
        bench.refuses(&whole[..whole.len() * (part - 1) / part], Refusal::Damaged, "cut off").await;
    }
    bench.refuses(&dng(4000, 3000, 1, Some(&image), None), Refusal::Damaged, "larger than what it holds").await;
    bench.refuses(&dng(20_000, 20_000, 1, Some(&image), None), Refusal::TooLarge, "far too large").await;
    assert!(bench.develop(&whole, Scale::Full).await.is_ok());
}

#[tokio::test]
async fn files_of_strangers_are_not_developed() {
    let bench = Bench::new();
    let raw = bench.dir.path().join("photo");
    std::fs::write(&raw, dng(64, 32, 1, Some(&samples(64, 32, |x, _| x * 100)), None)).expect("written");
    let result = bench.media.for_strangers().develop(&raw, Scale::Full, &bench.picture()).await;
    assert!(matches!(result, Err(Error::Undeveloped(Refusal::Unsupported))), "{result:?}");
}

/// `raws.tsv` holds the SHA-256 of what becomes of real camera files, or why nothing does. Every processor and compiler
/// so far gives the same.
#[tokio::test]
#[ignore = "needs camera files; run it with `mise run test:raw`"]
async fn real_camera_files_are_developed_as_ever() {
    let photos = PathBuf::from(std::env::var_os("ELEA_TEST_RAWS").expect("the directory with the camera files"));
    let bench = Bench::new();
    let expected = include_str!("raws.tsv");
    let mut found = String::new();
    for name in expected.lines().filter_map(|line| line.split('\t').next()) {
        found.push_str(name);
        for scale in [Scale::Full, Scale::Half] {
            let result = match bench.media.develop(&photos.join(name), scale, &bench.picture()).await {
                Ok(Developed { width, height, orientation, full, matrix }) => {
                    let mut hash = Sha256::new_with_prefix(format!("{full:?}{matrix:?}"));
                    hash.update(std::fs::read(bench.picture()).expect("readable"));
                    let hash: String = hash.finalize().iter().take(16).fold(String::new(), |mut text, byte| {
                        write!(text, "{byte:02x}").expect("into memory");
                        text
                    });
                    format!("{width}x{height} {} {hash}", orientation.exif())
                }
                Err(Error::Undeveloped(refusal)) => format!("{refusal:?}"),
                Err(error) => panic!("{name}: {error}"),
            };
            write!(found, "\t{result}").expect("into memory");
        }
        found.push('\n');
    }
    assert_eq!(found, expected, "now it is\n{found}");
}

/// Brightness from 0 to 1 at a place, in pixels of the sensor: blobs of many sizes, as trees and leaves have.
fn scene(x: f64, y: f64) -> f64 {
    let blob = |size: f64| {
        let (column, row) = ((x / size).floor(), (y / size).floor());
        let corner = |right: f64, low: f64| {
            let number = (column + right) * 127.1 + (row + low) * 311.7 + size;
            (number.sin() * 43_758.545_3).rem_euclid(1.0)
        };
        let [along, down] = [x / size - column, y / size - row].map(|part| part * part * (3.0 - 2.0 * part));
        let row = |low: f64| corner(0.0, low) * (1.0 - along) + corner(1.0, low) * along;
        row(0.0) * (1.0 - down) + row(1.0) * down
    };
    [5.0, 11.0, 23.0, 61.0, 170.0].map(blob).iter().sum::<f64>() / 5.0
}

/// What a camera shows of the scene: `width` pixels wide, turned by 90 degrees, cut off, straightened by `warp` and with
/// a curve.
fn shown(bench: &Bench, (width, height): (u16, u16), warp: impl Fn([f64; 2]) -> [f64; 2]) -> PathBuf {
    let half = f64::from(width.max(height)) / 2.0;
    let mut image = format!("P6\n{width} {height}\n255\n").into_bytes();
    for y in 0..height {
        for x in 0..width {
            let from_middle = |at: u16, side: u16| (f64::from(at) - (f64::from(side) - 1.0) / 2.0) / half;
            let [right, down] = warp([from_middle(x, width), from_middle(y, height)]);
            // The sensor lies on its side, so what is right on the picture is up on it.
            let (column, row) = (down * 800.0 + 799.5, 599.5 - right * 800.0);
            let level = (scene(column, row).powf(0.45) * 255.0).round();
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 0 to 255")]
            image.extend([level as u8; 3]);
        }
    }
    let path = bench.dir.path().join("shown.ppm");
    std::fs::write(&path, image).expect("written");
    path
}

#[tokio::test]
async fn the_picture_of_a_camera_is_found_on_its_sensor() {
    let bench = Bench::new();
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 0 to 60,000")]
    let sensor = samples(1600, 1200, |x, y| (scene(f64::from(x), f64::from(y)) * 60_000.0) as u16);
    let raw = dng(1600, 1200, 6, Some(&sensor), None);
    let (developed, _) = bench.develop(&raw, Scale::Full).await.expect("developed");
    let straightened = |[x, y]: [f64; 2]| {
        let scale = 0.96 + 0.03 * (x * x + y * y);
        [x * scale + 0.004, y * scale - 0.003]
    };
    let picture = shown(&bench, (1160, 1560), straightened);
    let warp = bench.media.align(&picture, &bench.picture(), &developed).await.expect("compared").expect("found");
    for place in [[0.0, 0.0], [0.7, -0.9], [-0.7, 0.9], [0.4, 0.4]] {
        let [found, is] = [warp.at(place), straightened(place)];
        let off = (found[0] - is[0]).hypot(found[1] - is[1]) * 800.0;
        assert!(off < 0.6, "{off} pixels at {place:?}: {warp:?}");
    }
    let other = shown(&bench, (1160, 1560), |[x, y]| [x + 40.0, y]);
    assert_eq!(bench.media.align(&other, &bench.picture(), &developed).await.expect("compared"), None);
}
