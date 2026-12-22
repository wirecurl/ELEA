//! Photos for testing the duplicate finder, made from procedurally rendered scenes with vips, ffmpeg and exiftool.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

const WIDTH: usize = 1024;
const HEIGHT: usize = 768;

fn tool<S: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = S>) {
    let output = Command::new(program)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("{program} could not run ({error}); the tests need vips, ffmpeg and exiftool"));
    assert!(output.status.success(), "{program} failed: {}", String::from_utf8_lossy(&output.stderr));
}

/// A deterministic pseudo-random generator (xorshift), so a seed always renders the same scene.
struct Random(u64);

impl Random {
    fn new(seed: u32) -> Self {
        Self(u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A value in 0..1.
    fn unit(&mut self) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "53 random bits fit an f64 exactly")]
        let value = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        value
    }
}

/// Smooth noise at several scales plus a few shapes and grain: enough detail at every frequency to look like a
/// photo to a perceptual hash. `shift` moves the scene, as a hand-held camera between two shots.
fn scene(seed: u32, shift: (usize, usize), grain_seed: u32) -> Vec<u8> {
    let mut random = Random::new(seed);
    let (full_width, full_height) = (WIDTH + 64, HEIGHT + 64);
    let mut pixels = vec![0.0f64; full_width * full_height * 3];
    for (octave, cell) in [256usize, 128, 64, 32, 16].into_iter().enumerate() {
        let weight = 0.5f64.powi(i32::try_from(octave).expect("few octaves"));
        let (columns, rows) = (full_width / cell + 2, full_height / cell + 2);
        let lattice: Vec<f64> = (0..columns * rows * 3).map(|_| random.unit()).collect();
        for y in 0..full_height {
            for x in 0..full_width {
                let (cx, cy) = (x / cell, y / cell);
                let fx = smooth(f64_of(x % cell) / f64_of(cell));
                let fy = smooth(f64_of(y % cell) / f64_of(cell));
                for channel in 0..3 {
                    let at = |column: usize, row: usize| lattice[(row * columns + column) * 3 + channel];
                    let top = at(cx, cy) * (1.0 - fx) + at(cx + 1, cy) * fx;
                    let bottom = at(cx, cy + 1) * (1.0 - fx) + at(cx + 1, cy + 1) * fx;
                    pixels[(y * full_width + x) * 3 + channel] += weight * (top * (1.0 - fy) + bottom * fy);
                }
            }
        }
    }
    for _ in 0..6 {
        let (cx, cy) = (random.unit() * f64_of(full_width), random.unit() * f64_of(full_height));
        let radius = 40.0 + random.unit() * 160.0;
        let colour = [random.unit() * 2.0, random.unit() * 2.0, random.unit() * 2.0];
        let square = random.unit() < 0.5;
        for y in 0..full_height {
            for x in 0..full_width {
                let (dx, dy) = ((f64_of(x) - cx).abs(), (f64_of(y) - cy).abs());
                let inside = if square { dx.max(dy) < radius } else { dx.hypot(dy) < radius };
                if inside {
                    for channel in 0..3 {
                        let pixel = &mut pixels[(y * full_width + x) * 3 + channel];
                        *pixel = *pixel * 0.3 + colour[channel] * 0.7;
                    }
                }
            }
        }
    }
    let mut grain = Random::new(grain_seed.wrapping_add(7919));
    let mut out = Vec::with_capacity(WIDTH * HEIGHT * 3);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            for channel in 0..3 {
                let value = pixels[((y + shift.1) * full_width + x + shift.0) * 3 + channel] / 1.94 * 255.0;
                let noisy = value + (grain.unit() - 0.5) * 12.0;
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0..=255")]
                out.push(noisy.round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    out
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

fn f64_of(value: usize) -> f64 {
    f64::from(u32::try_from(value).expect("small"))
}

/// Writes a rendered scene as a binary PPM, which vips reads.
fn write_scene(dir: &Path, name: &str, seed: u32, shift: (usize, usize), grain: u32) -> PathBuf {
    let path = dir.join(format!("{name}.ppm"));
    let mut bytes = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    bytes.extend(scene(seed, shift, grain));
    std::fs::write(&path, bytes).expect("write the scene");
    path
}

fn vips(args: &[&OsStr]) {
    tool("vips", args);
}

pub fn exiftool(path: &Path, tags: &[&str]) {
    let args = ["-q", "-overwrite_original"].iter().map(OsStr::new).chain(tags.iter().map(OsStr::new));
    tool("exiftool", args.chain([path.as_os_str()]));
}

/// A camera JPEG of scene `seed` at quality 92 with `tags`.
pub fn photo(dir: &Path, name: &str, seed: u32, shift: (usize, usize), tags: &[&str]) -> PathBuf {
    let ppm = write_scene(dir, name, seed, shift, seed.wrapping_add(u32::try_from(shift.0).expect("small")));
    let path = dir.join(format!("{name}.jpg"));
    let target = format!("{}[Q=92]", path.display());
    vips(&[OsStr::new("copy"), ppm.as_os_str(), OsStr::new(&target)]);
    if !tags.is_empty() {
        exiftool(&path, tags);
    }
    path
}

/// Converts `source` with a vips operation into `name`, whose suffix may carry save options (`out.jpg[Q=50]`).
pub fn convert(dir: &Path, source: &Path, name: &str, operation: &[&str]) -> PathBuf {
    let file = name.split('[').next().expect("a name");
    let path = dir.join(file);
    let target = dir.join(name);
    let mut args: Vec<&OsStr> = vec![OsStr::new(operation[0]), source.as_os_str(), target.as_os_str()];
    args.extend(operation[1..].iter().map(OsStr::new));
    vips(&args);
    path
}

/// An MP4 that pans over scene `seed` for `seconds`, H.264 at `crf`, `width` pixels wide.
pub fn video(dir: &Path, name: &str, seed: u32, seconds: f64, crf: u8, width: u32) -> PathBuf {
    let ppm = write_scene(dir, &format!("{name}-scene"), seed, (0, 0), seed);
    let path = dir.join(format!("{name}.mp4"));
    let filter = format!("crop=640:480:x='t*40':y='t*20',scale={width}:-2,format=yuv420p");
    let duration = seconds.to_string();
    let crf = crf.to_string();
    let args = [
        OsStr::new("-v"),
        OsStr::new("error"),
        OsStr::new("-y"),
        OsStr::new("-loop"),
        OsStr::new("1"),
        OsStr::new("-framerate"),
        OsStr::new("30"),
        OsStr::new("-i"),
        ppm.as_os_str(),
        OsStr::new("-t"),
        OsStr::new(&duration),
        OsStr::new("-vf"),
        OsStr::new(&filter),
        OsStr::new("-c:v"),
        OsStr::new("libx264"),
        OsStr::new("-crf"),
        OsStr::new(&crf),
        path.as_os_str(),
    ];
    tool("ffmpeg", args);
    path
}

/// Re-encodes `source` into `name` with ffmpeg's extra `args`, as a messenger does.
pub fn reencode(dir: &Path, source: &Path, name: &str, args: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let head = [OsStr::new("-v"), OsStr::new("error"), OsStr::new("-y"), OsStr::new("-i"), source.as_os_str()];
    tool("ffmpeg", head.into_iter().chain(args.iter().map(OsStr::new)).chain([path.as_os_str()]));
    path
}
