//! Measures how close presets come to the program they were made for, on photos exported from it.
//!
//! `ELEA_PRESET_PAIRS` names a folder. For each preset, say `warm.xmp`, it holds the same photo as `warm-before.jpg`,
//! exported without the preset, and as `warm-after.jpg`, exported with nothing but the preset. Any size and format
//! that vips reads will do.

use std::{collections::BTreeMap, env, fs, path::Path, process::Command, sync::Arc};

use elea_color::{Develop, Lut, Space};

use super::read;

const SIDE: &str = "1024x1024";
/// Differences in hundredths of Oklab; about 2 are just visible side by side.
const HUNDREDTHS: f64 = 100.0;

/// The size and the pixels as sRGB of 8 bits per channel.
pub(super) fn pixels(photo: &Path) -> (String, Vec<u8>) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let written = directory.path().join("small.ppm");
    let vips = Command::new("vipsthumbnail")
        .arg(photo)
        .args(["--size", SIDE, "--export-profile", "srgb", "-o"])
        .arg(&written)
        .status()
        .expect("vipsthumbnail runs");
    assert!(vips.success(), "vips reads {}", photo.display());
    let bytes = fs::read(written).expect("a picture");
    // Magic number, size and largest value are lines of their own, with comments among them.
    let mut lines = bytes.split_inclusive(|byte| *byte == b'\n');
    let mut header = || lines.find(|line| !line.starts_with(b"#")).unwrap_or_default();
    assert_eq!(header(), b"P6\n", "{} is in colour", photo.display());
    let size = String::from_utf8_lossy(header()).trim().to_owned();
    assert_eq!(header(), b"255\n", "8 bits per channel");
    (size, lines.flatten().copied().collect())
}

pub(super) fn oklab(pixel: [u8; 3]) -> [f64; 3] {
    let light = pixel.map(|channel| {
        let encoded = f64::from(channel) / 255.0;
        if encoded <= 0.040_45 { encoded / 12.92 } else { ((encoded + 0.055) / 1.055).powf(2.4) }
    });
    let sum = |[x, y, z]: [f64; 3], by: [f64; 3]| x * by[0] + y * by[1] + z * by[2];
    let cones = [
        [0.412_221_470_8, 0.536_332_536_3, 0.051_445_992_9],
        [0.211_903_498_2, 0.680_699_545_1, 0.107_396_956_6],
        [0.088_302_461_9, 0.281_718_837_6, 0.629_978_700_5],
    ]
    .map(|row| sum(light, row).cbrt());
    [
        [0.210_454_255_3, 0.793_617_785, -0.004_072_046_8],
        [1.977_998_495_1, -2.428_592_205, 0.450_593_709_9],
        [0.025_904_037_1, 0.782_771_766_2, -0.808_675_766],
    ]
    .map(|row| sum(cones, row))
}

/// The mean, the value 95 % stay below, and the mean of how much lighter and more colourful the first is.
fn compare(ours: &[u8], theirs: &[u8]) -> [f64; 4] {
    let mut differences = Vec::new();
    let (mut lighter, mut stronger) = (0.0, 0.0);
    for (one, other) in ours.as_chunks::<3>().0.iter().zip(theirs.as_chunks::<3>().0) {
        let (one, other) = (oklab(*one), oklab(*other));
        let [l, a, b] = [one[0] - other[0], one[1] - other[1], one[2] - other[2]];
        differences.push((l * l + a * a + b * b).sqrt());
        lighter += l;
        stronger += one[1].hypot(one[2]) - other[1].hypot(other[2]);
    }
    assert!(!differences.is_empty(), "the photos have pixels");
    differences.sort_by(f64::total_cmp);
    #[expect(clippy::cast_precision_loss, reason = "a small picture")]
    let count = differences.len() as f64;
    let sum: f64 = differences.iter().sum();
    let most = differences[differences.len() * 95 / 100];
    [sum / count, most, lighter / count, stronger / count].map(|value| value * HUNDREDTHS)
}

#[test]
#[ignore = "needs presets with photos before and after them: see the top of the file"]
fn presets_come_close_to_the_program_they_were_made_for() {
    let folder = env::var_os("ELEA_PRESET_PAIRS").expect("ELEA_PRESET_PAIRS names the folder with the pairs");
    let files: BTreeMap<String, _> = fs::read_dir(folder)
        .expect("a readable folder")
        .map(|entry| entry.expect("a readable entry").path())
        .filter_map(|path| Some((path.file_name()?.to_str()?.to_owned(), path)))
        .collect();
    let photo = |name: &str| files.iter().find(|(file, _)| file.rsplit_once('.').is_some_and(|(stem, _)| stem == name));
    let mut compared = 0;
    println!("{:<32} {:>6} {:>6} {:>8} {:>8}", "hundredths of Oklab", "mean", "95 %", "lighter", "stronger");
    for (file, path) in &files {
        let Some((stem, _)) = file.rsplit_once('.') else { continue };
        let (Some((_, before)), Some((_, after))) = (photo(&format!("{stem}-before")), photo(&format!("{stem}-after")))
        else {
            continue;
        };
        let contents = read(file, &fs::read(path).expect("a readable preset"), None);
        let Some((_, found)) = contents.found.into_iter().next() else {
            panic!("{file} holds no preset: {:?}", contents.failed);
        };
        let develop = Develop::new(&found.adjustments, found.cube.map(Arc::new)).expect("a look that is known");
        let ((size, mut ours), (other_size, theirs)) = (pixels(before), pixels(after));
        assert_eq!(size, other_size, "both photos of {file} have the same size and no crop");
        let [plain, ..] = compare(&ours, &theirs);
        Lut::new(&develop, Space::Srgb, Lut::SIZE).apply_8(&mut ours);
        let [mean, most, lighter, stronger] = compare(&ours, &theirs);
        println!("{stem:<32} {mean:>6.2} {most:>6.2} {lighter:>+8.2} {stronger:>+8.2}   without the preset {plain:.2}");
        for note in found.notes {
            println!("    not as in the file: {:?} {}", note.kind, note.detail.unwrap_or_default());
        }
        compared += 1;
    }
    assert!(compared > 0, "the folder holds a preset with photos before and after it");
}
