//! What there may be to work on, and with which numbers.

use elea_detail::{Amounts, Detail, MAX_AMOUNT, RADII};

use crate::made::{ALL, NOTHING, Picture, grainy};

#[test]
fn no_amount_changes_nothing() {
    for (radius, protection) in [(0.5, 0.0), (1.0, 30.0), (3.0, 100.0), (f64::NAN, f64::INFINITY)] {
        assert_eq!(Detail::new(&Amounts { radius, protection, ..NOTHING }, 1.0), None);
    }
    for least in [-1.0, f64::NEG_INFINITY, f64::NAN] {
        let amounts = Amounts { sharpness: least, noise: least, color_noise: least, ..NOTHING };
        assert_eq!(Detail::new(&amounts, 1.0), None, "{least}");
    }
}

#[test]
fn the_smallest_picture_of_a_photo_shows_none_of_it() {
    for scale in [0.0, 1e-9, -1.0, f64::NAN] {
        assert_eq!(Detail::new(&ALL, scale), None, "{scale}");
    }
}

#[test]
fn no_number_is_too_much() {
    let odd = [f64::NAN, f64::NEG_INFINITY, -1.0, 0.0, 1e-300, 0.6, 50.0, 100.0, 1e300, f64::INFINITY];
    let photo = Picture::new((19, 11), |column, row| grainy([120.0, 90.0, 70.0], 30.0, column, row));
    let sets: [fn(&mut Amounts, f64); 5] = [
        |amounts, value| amounts.sharpness = value,
        |amounts, value| amounts.radius = value,
        |amounts, value| amounts.protection = value,
        |amounts, value| amounts.noise = value,
        |amounts, value| amounts.color_noise = value,
    ];
    for value in odd {
        for scale in odd {
            for set in sets {
                let mut amounts = ALL;
                set(&mut amounts, value);
                if let Some(detail) = Detail::new(&amounts, scale) {
                    assert_eq!(detail.draw(&photo.pixels, photo.width).len(), photo.pixels.len());
                }
            }
        }
    }
}

#[test]
fn what_is_out_of_range_counts_as_the_closest() {
    let most = Amounts { sharpness: 1e9, radius: 99.0, protection: 1e9, noise: 1e9, color_noise: 1e9 };
    let [_, radius] = RADII;
    let all = MAX_AMOUNT;
    let closest = Amounts { sharpness: all, radius, protection: all, noise: all, color_noise: all };
    assert_eq!(Detail::new(&most, 7.0), Detail::new(&closest, 1.0));
}

#[test]
fn pictures_may_be_as_thin_as_a_pixel() {
    let wide = Amounts { sharpness: 100.0, radius: 3.0, protection: 0.0, noise: 100.0, color_noise: 100.0 };
    for size in [(1, 1), (1, 2), (2, 1), (1, 90), (90, 1), (3, 5), (7, 8), (8, 9), (17, 2)] {
        for amounts in [ALL, wide] {
            let even = Picture::new(size, |_, _| [200.0, 120.0, 40.0]);
            assert_eq!(even.drawn(&amounts), even, "{size:?}: what is even stays");
            let rough = Picture::new(size, |column, row| grainy([128.0; 3], 40.0, column, row));
            assert_eq!(rough.drawn(&amounts).pixels.len(), size.0 * size.1);
        }
    }
}

#[test]
fn no_picture_stays_none() {
    let detail = Detail::new(&ALL, 1.0).expect("something to do");
    assert_eq!(detail.draw::<u8>(&[], 0), [] as [[u8; 3]; 0]);
    assert_eq!(detail.draw::<u16>(&[], 40), [] as [[u16; 3]; 0]);
    assert_eq!(detail.needed(0..0, 0), 0..0);
}

#[test]
fn black_and_white_stay_within_their_range() {
    let photo = Picture::new((64, 64), |column, _| if column % 16 < 8 { [0.0; 3] } else { [255.0; 3] });
    let sharp = photo.drawn(&Amounts { sharpness: 100.0, protection: 0.0, ..NOTHING });
    assert_eq!(sharp, photo);
}

#[test]
fn eight_bits_come_out_as_sixteen_do() {
    let bytes: Vec<[u8; 3]> =
        (0..90 * 70).map(|index| grainy([160.0, 120.0, 90.0], 9.0, index % 90, index / 90).map(|v| v as u8)).collect();
    let fine: Vec<[u16; 3]> = bytes.iter().map(|pixel| pixel.map(|value| u16::from(value) * 257)).collect();
    let detail = Detail::new(&ALL, 1.0).expect("something to do");
    let fine = detail.draw(&fine, 90);
    for (byte, fine) in detail.draw(&bytes, 90).iter().zip(&fine) {
        for (byte, fine) in byte.iter().zip(fine) {
            assert!((f64::from(*byte) - f64::from(*fine) / 257.0).abs() <= 0.51, "{byte} and {fine}");
        }
    }
}
