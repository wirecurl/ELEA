//! Shows what styles make of photos, side by side: as they are, with the exact settings, fitted to the photo, and
//! fitted after a prototype of light that depends on the place.
//!
//! `ELEA_SHEET_PHOTOS` names a folder with photos, of any format that vips reads, and `ELEA_SHEET_OUT` one for the
//! sheets. `ELEA_SHEET_PRESETS` may name a folder with presets, which are shown beside the built-in looks. A sheet has
//! a photo in each row; that of the correction without a style has as its third column the shadows slider brightening
//! as much as the prototype. What is printed names the rows with the settings chosen for them. This takes long in a
//! debug build.

use std::{
    collections::BTreeMap,
    env, fs, mem,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Instant,
};

use elea_color::{Cube, Develop, Lut, Picture, Space, built_in_looks, corrected, fitted};
use elea_protocol::{Adjustments, Look, PROCESS};
use image::{RgbImage, codecs::jpeg::JpegEncoder, imageops};

use super::pairs::{oklab, pixels};
use super::read;
use local::Map;

mod local;

/// A cell of a sheet.
const CELL: (u32, u32) = (330, 250);
const ROWS: usize = 14;

struct Style {
    name: String,
    adjustments: Adjustments,
    cube: Option<Arc<Cube>>,
}

struct Photo {
    name: String,
    picture: RgbImage,
    lit: RgbImage,
}

/// What a sheet shows of a photo and the settings that were chosen.
struct Row {
    pictures: Vec<RgbImage>,
    settings: Adjustments,
}

/// The parts without any light or shadow left, how far skin is from its hue and how much more colourful it is, and
/// the mean lightness.
#[derive(Debug, Clone, Copy, Default)]
struct Numbers {
    lost: f64,
    sunk: f64,
    skin: Option<[f64; 2]>,
    light: f64,
}

fn files(folder: &str) -> Vec<PathBuf> {
    let folder = env::var_os(folder).unwrap_or_else(|| panic!("{folder} names a folder"));
    let entries = fs::read_dir(folder).expect("a readable folder");
    let mut files: Vec<PathBuf> = entries.map(|entry| entry.expect("a readable entry").path()).collect();
    files.sort();
    files
}

fn name(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn styles() -> Vec<Style> {
    let looks = built_in_looks().keys().map(|key| Style {
        name: key.clone(),
        adjustments: Adjustments {
            look: Some(Look { name: key.clone(), lut: None, strength: 100.0 }),
            ..Adjustments::default()
        },
        cube: None,
    });
    let mut styles: Vec<Style> = looks.collect();
    if env::var_os("ELEA_SHEET_PRESETS").is_some() {
        for path in files("ELEA_SHEET_PRESETS") {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            let contents = read(&file, &fs::read(&path).expect("a readable preset"), None);
            assert!(!contents.found.is_empty(), "{file} holds no preset: {:?}", contents.failed);
            for (index, (_, mut found)) in contents.found.into_iter().enumerate() {
                if let (Some(look), Some(_)) = (&mut found.adjustments.look, &found.cube) {
                    // Any hash says that the table is given.
                    look.lut = Some("0".repeat(64));
                }
                styles.push(Style {
                    name: format!("{}{}", name(&path), if index == 0 { String::new() } else { format!("-{index}") }),
                    adjustments: found.adjustments,
                    cube: found.cube.map(Arc::new),
                });
            }
        }
    }
    styles
}

fn photo(path: &Path) -> Photo {
    let (size, pixels) = pixels(path);
    let (width, height) = size.split_once(' ').expect("width and height");
    let size = |side: &str| side.parse().expect("a number");
    let picture = RgbImage::from_raw(size(width), size(height), pixels).expect("as many pixels as the size says");
    let mut lit = picture.clone();
    let map = Map::new(&lit, across(&picture));
    map.apply(&mut lit, across(&picture), map.wanted());
    // Enough for a cell, and four times as quick.
    let half =
        |picture: &RgbImage| imageops::thumbnail(picture, (picture.width() / 2).max(1), (picture.height() / 2).max(1));
    Photo { name: name(path), picture: half(&picture), lit: half(&lit) }
}

fn photos() -> Vec<Photo> {
    let files = files("ELEA_SHEET_PHOTOS");
    // A list of sources may lie beside them.
    let photos: Vec<Photo> =
        files.iter().filter(|path| path.extension().is_some_and(|end| end != "md")).map(|path| photo(path)).collect();
    assert!(!photos.is_empty(), "the folder holds photos");
    photos
}

fn across(picture: &RgbImage) -> usize {
    usize::try_from(picture.width()).expect("a small picture")
}

fn finished(picture: &RgbImage, settings: &Adjustments, cube: Option<&Arc<Cube>>) -> RgbImage {
    let mut picture = picture.clone();
    let develop = Develop::new(settings, cube.cloned()).expect("a known look");
    Lut::new(&develop, Space::Srgb, Lut::SIZE).apply_8(&mut picture);
    picture
}

fn numbers(before: &RgbImage, after: &RgbImage) -> Numbers {
    let (mut lost, mut sunk, mut light, mut count) = (0.0, 0.0, 0.0, 0.0);
    let (mut old, mut new, mut skin) = ([0.0; 2], [0.0; 2], 0.0);
    for (before, after) in before.pixels().zip(after.pixels()) {
        let [_, a, b] = oklab(before.0);
        let lab = oklab(after.0);
        count += 1.0;
        light += lab[0];
        lost += if after.0.iter().any(|channel| *channel >= 254) { 1.0 } else { 0.0 };
        sunk += if after.0.iter().all(|channel| *channel <= 8) { 1.0 } else { 0.0 };
        if (41.0..69.0).contains(&b.atan2(a).to_degrees()) && (0.035..0.13).contains(&a.hypot(b)) {
            skin += 1.0;
            old = [old[0] + a, old[1] + b];
            new = [new[0] + lab[1], new[1] + lab[2]];
        }
    }
    let hue = |[a, b]: [f64; 2]| b.atan2(a).to_degrees();
    let turned = (hue(new) - hue(old) + 180.0).rem_euclid(360.0) - 180.0;
    let stronger = new[0].hypot(new[1]) / old[0].hypot(old[1]);
    // A grey has no hue.
    let skin = (skin > 0.05 * count && stronger > 0.1).then(|| [turned.abs(), stronger]);
    Numbers { lost: lost / count, sunk: sunk / count, skin, light: light / count }
}

/// The settings with as much of the shadows slider as brightens what `lit` brightened just as much.
fn with_shadows_instead(photo: &Photo, settings: &Adjustments, lit: &RgbImage) -> Adjustments {
    let lifted: Vec<bool> =
        photo.picture.pixels().zip(photo.lit.pixels()).map(|(a, b)| b.0[1] > a.0[1].saturating_add(8)).collect();
    let light = |picture: &RgbImage| -> f64 {
        picture.pixels().zip(&lifted).filter(|(_, lifted)| **lifted).map(|(pixel, _)| oklab(pixel.0)[0]).sum()
    };
    let wanted = light(lit);
    let mut best = (f64::INFINITY, settings.clone());
    for step in 0..=10 {
        let shadows = (settings.shadows + f64::from(step) * 10.0).min(100.0);
        let tried = Adjustments { shadows, ..settings.clone() };
        let off = (light(&finished(&photo.picture, &tried, None)) - wanted).abs();
        if off < best.0 {
            best = (off, tried);
        }
    }
    best.1
}

/// Rows of `make`'s pictures for all photos in sheets of [`ROWS`], and what it chose.
fn sheets(name: &str, photos: &[Photo], make: impl Fn(&Photo) -> Row + Sync) {
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let rows: Vec<Row> = thread::scope(|scope| {
        let make = &make;
        let part = photos.len().div_ceil(workers).max(1);
        let work: Vec<_> = photos
            .chunks(part)
            .map(|photos| scope.spawn(move || photos.iter().map(make).collect::<Vec<_>>()))
            .collect();
        work.into_iter().flat_map(|part| part.join().expect("no panic")).collect()
    });
    let folder = PathBuf::from(env::var_os("ELEA_SHEET_OUT").expect("ELEA_SHEET_OUT names the folder for the sheets"));
    fs::create_dir_all(&folder).expect("a folder that can be written");
    println!("\n{name}");
    for (page, (rows, photos)) in rows.chunks(ROWS).zip(photos.chunks(ROWS)).enumerate() {
        let columns = rows.iter().map(|row| row.pictures.len()).max().unwrap_or_default();
        let count = |count: usize| u32::try_from(count).expect("a few");
        let mut sheet = RgbImage::from_pixel(CELL.0 * count(columns), CELL.1 * count(rows.len()), image::Rgb([128; 3]));
        for (line, (row, photo)) in rows.iter().zip(photos).enumerate() {
            for (column, picture) in row.pictures.iter().enumerate() {
                let (left, top) = (CELL.0 * count(column), CELL.1 * count(line));
                imageops::replace(&mut sheet, picture, i64::from(left), i64::from(top));
            }
            let settings = serde_json::to_string(&row.settings).expect("settings are JSON");
            println!("  sheet {page} row {line} {:<16} {settings}", photo.name);
        }
        let file = fs::File::create(folder.join(format!("{name}-{page}.jpg"))).expect("a file that can be written");
        JpegEncoder::new_with_quality(file, 90).encode_image(&sheet).expect("a picture");
    }
}

fn cell(picture: &RgbImage) -> RgbImage {
    let (width, height) = picture.dimensions();
    let part = (f64::from(CELL.0 - 4) / f64::from(width)).min(f64::from(CELL.1 - 4) / f64::from(height)).min(1.0);
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "at most the size of a cell")]
    let side = |side: u32| (f64::from(side) * part).round().max(1.0) as u32;
    imageops::thumbnail(picture, side(width), side(height))
}

fn summary(label: &str, all: &[Numbers]) {
    #[expect(clippy::cast_precision_loss, reason = "a few photos")]
    let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len().max(1) as f64;
    let of = |value: fn(&Numbers) -> f64| all.iter().map(value).collect::<Vec<_>>();
    let light = of(|numbers| numbers.light);
    let middle = mean(&light);
    let spread = mean(&light.iter().map(|light| (light - middle).powi(2)).collect::<Vec<_>>()).sqrt();
    let skin: Vec<[f64; 2]> = all.iter().filter_map(|numbers| numbers.skin).collect();
    println!(
        "  {label:<10} light lost {:>5.2} %  shadow lost {:>5.2} %  skin turned {:>4.1} deg, chroma x {:.2}  series spread {:.3}",
        100.0 * mean(&of(|numbers| numbers.lost)),
        100.0 * mean(&of(|numbers| numbers.sunk)),
        mean(&skin.iter().map(|[hue, _]| *hue).collect::<Vec<_>>()),
        mean(&skin.iter().map(|[_, chroma]| *chroma).collect::<Vec<_>>()),
        spread,
    );
}

#[test]
#[ignore = "needs photos: see the top of the file"]
fn sheets_of_styles_on_photos() {
    let photos = photos();
    let own = Adjustments { process: Some(PROCESS), ..Adjustments::default() };

    sheets("auto", &photos, |photo| {
        let auto =
            |picture: &RgbImage| corrected(&Picture::new(picture, across(picture)), &own, None).expect("no look");
        let settings = auto(&photo.picture);
        let place = finished(&photo.lit, &auto(&photo.lit), None);
        let shadows = finished(&photo.picture, &with_shadows_instead(photo, &settings, &place), None);
        let global = finished(&photo.picture, &settings, None);
        Row { pictures: [&photo.picture, &global, &shadows, &place].map(cell).into(), settings }
    });

    let measured = Mutex::new(BTreeMap::<usize, Vec<Numbers>>::new());
    for style in styles() {
        let cube = style.cube.as_ref();
        sheets(&style.name, &photos, |photo| {
            let fit = |picture: &RgbImage| {
                let picture = Picture::new(picture, across(picture));
                fitted(&picture, &own, &style.adjustments, cube).expect("a known look")
            };
            let settings = fit(&photo.picture);
            let fixed = finished(&photo.picture, &style.adjustments, cube);
            let global = finished(&photo.picture, &settings, cube);
            let place = finished(&photo.lit, &fit(&photo.lit), cube);
            let mut measured = measured.lock().expect("no panic elsewhere");
            for (column, picture) in [&fixed, &global, &place].into_iter().enumerate() {
                measured.entry(column).or_default().push(numbers(&photo.picture, picture));
            }
            Row { pictures: [&photo.picture, &fixed, &global, &place].map(cell).into(), settings }
        });
        for (column, numbers) in mem::take(&mut *measured.lock().expect("no panic elsewhere")) {
            summary(["exact", "adaptive", "with place"][column], &numbers);
        }
    }
}

#[test]
#[ignore = "needs photos, and says something only in a release build on an idle machine"]
fn how_long_it_takes() {
    let milliseconds = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
    let noise = |width: usize, height: usize| -> Vec<u8> {
        (0..width * height * 3).map(|at| ((at / 90 * 7 + at % 13) % 251).to_le_bytes()[0]).collect()
    };
    let (photos, styles, own) = (photos(), styles(), Adjustments { process: Some(PROCESS), ..Adjustments::default() });
    let start = Instant::now();
    let pictures: Vec<_> = photos.iter().map(|photo| Picture::new(&photo.picture, across(&photo.picture))).collect();
    let measured = milliseconds(start);
    let start = Instant::now();
    for (picture, style) in pictures.iter().flat_map(|picture| styles.iter().map(move |style| (picture, style))) {
        fitted(picture, &own, &style.adjustments, style.cube.as_ref()).expect("a known look");
    }
    println!(
        "{} photos: measuring all {measured:.0} ms, fitting {} styles to all on one core {:.0} ms",
        photos.len(),
        styles.len(),
        milliseconds(start)
    );
    let wanted = Map::new(&[vec![20; 64 * 32 * 3], vec![230; 64 * 32 * 3]].concat(), 64).wanted();
    assert_ne!(wanted, local::Amount::default(), "something to draw");
    for (megapixels, width, height) in [(12, 4000, 3000), (50, 8160, 6120), (100, 11_648, 8736)] {
        let mut pixels = noise(width, height);
        let start = Instant::now();
        let map = Map::new(&pixels, width);
        let mapped = milliseconds(start);
        let start = Instant::now();
        map.apply(&mut pixels, width, wanted);
        let applied = milliseconds(start);
        let develop = Develop::new(&styles[0].adjustments, None).expect("a built-in look");
        let lut = Lut::new(&develop, Space::Srgb, Lut::SIZE);
        let start = Instant::now();
        lut.apply_8(&mut pixels);
        println!(
            "{megapixels} megapixels: map of the light {mapped:.0} ms, drawing it on all cores {applied:.0} ms, a table of colours on one {:.0} ms",
            milliseconds(start)
        );
    }
}
