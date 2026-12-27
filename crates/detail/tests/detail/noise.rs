//! Taking noise away.

use elea_detail::Amounts;

use crate::made::{NOTHING, Picture, grain, grainy, light, red};

const LIGHT: Amounts = Amounts { noise: 60.0, ..NOTHING };
const COLOR: Amounts = Amounts { color_noise: 70.0, ..NOTHING };

#[test]
fn grain_goes_and_brightness_and_colour_stay() {
    for color in [[230.0, 226.0, 220.0], [120.0, 150.0, 200.0], [60.0, 50.0, 44.0]] {
        let photo = Picture::new((160, 160), |column, row| grainy(color, 8.0, column, row));
        let drawn = photo.drawn(&Amounts { color_noise: 70.0, ..LIGHT });
        for of in [light as fn(_) -> _, red] {
            let ((mean, before), (still, after)) = (photo.spread(16..144, of), drawn.spread(16..144, of));
            assert!(after < 0.15 * before, "{color:?}: {after:.2} of {before:.2} is left");
            assert!((mean - still).abs() < 0.2, "{color:?}: {mean:.2} and {still:.2}");
        }
    }
}

#[test]
fn an_edge_and_a_line_stay_where_grain_goes() {
    let clean = |column: usize| if column < 80 || column == 120 { [60.0; 3] } else { [190.0; 3] };
    let photo = Picture::new((160, 160), |column, row| {
        let more = 8.0 * grain(column, row, 0);
        clean(column).map(|value| value + more)
    });
    let drawn = photo.drawn(&LIGHT);
    for column in 16..144 {
        let (mean, _) = drawn.spread(column..column + 1, light);
        assert!((mean - clean(column)[0]).abs() < 5.0, "{column}: {mean:.1}");
    }
    // Nor does grain stay beside them.
    for columns in [74..79, 81..86, 114..119] {
        let ((_, before), (_, after)) = (photo.spread(columns.clone(), light), drawn.spread(columns.clone(), light));
        assert!(after < 0.6 * before, "{columns:?}: {after:.2} of {before:.2} is left");
    }
}

#[test]
fn fine_structure_stays_where_there_is_less_noise_than_it_is_strong() {
    let photo = Picture::new((128, 128), |column, row| {
        [128.0 + 30.0 * ((column as f64 * 1.3).sin() + (row as f64 * 0.9).sin()); 3]
    });
    let drawn = photo.drawn(&LIGHT);
    assert!(photo.off(&drawn) < 0.12 * photo.spread(0..128, light).1, "{}", photo.off(&drawn));
}

/// Cameras have more noise in dark parts, so taking the same everywhere would leave it on dark skin.
#[test]
fn noise_goes_from_every_tone_of_skin_alike() {
    // Some of the scale by Ellis Monk, <https://skintone.google>.
    let tones = [[246, 237, 228], [234, 218, 186], [160, 126, 86], [96, 65, 52], [41, 36, 32]];
    let left = tones.map(|tone| {
        let color = tone.map(f64::from);
        let strength = 7.0 * (light(color).max(40.0) / 128.0).powf(-0.2);
        let photo = Picture::new((160, 160), |column, row| grainy(color, strength, column, row));
        photo.drawn(&Amounts { noise: 45.0, ..NOTHING }).spread(16..144, light).1 / photo.spread(16..144, light).1
    });
    let (least, most) = left.iter().fold((1.0_f64, 0.0_f64), |(least, most), part| (least.min(*part), most.max(*part)));
    assert!(most < 0.5 && most - least < 0.06, "{left:.2?}");
}

#[test]
fn noise_in_the_light_and_in_the_colour_go_separately() {
    let photo = Picture::new((96, 96), |column, row| grainy([150.0, 120.0, 100.0], 10.0, column, row));
    let (lighter, calmer) = (photo.drawn(&LIGHT), photo.drawn(&COLOR));
    for index in 0..96 * 96 {
        let (column, row) = (index % 96, index / 96);
        let before = photo.at(column, row);
        let [of_light, of_color] = [&lighter, &calmer].map(|drawn| drawn.at(column, row));
        assert!((red(of_light) - red(before)).abs() < 0.02);
        assert!((light(of_color) - light(before)).abs() < 0.02);
    }
}

#[test]
fn colours_do_not_run_into_each_other() {
    let color = |column: usize| if column < 80 { [200.0, 60.0, 60.0] } else { [104.0; 3] };
    let photo = Picture::new((160, 96), |column, row| grainy(color(column), 6.0, column, row));
    let drawn = photo.drawn(&COLOR);
    for column in (70..79).chain(82..90) {
        let (mean, _) = drawn.spread(column..column + 1, red);
        assert!((mean - red(color(column))).abs() < 4.0, "{column}: {mean:.1} instead of {:.1}", red(color(column)));
    }
}

#[test]
fn a_larger_amount_takes_more() {
    let photo = Picture::new((128, 128), |column, row| grainy([128.0; 3], 14.0, column, row));
    for (amounts, of) in [(LIGHT, light as fn(_) -> _), (COLOR, red)] {
        let left = [10.0, 30.0, 50.0, 80.0].map(|amount| {
            let part = |of: f64| if of > 0.0 { amount } else { 0.0 };
            let amounts = Amounts { noise: part(amounts.noise), color_noise: part(amounts.color_noise), ..NOTHING };
            photo.drawn(&amounts).spread(0..128, of).1
        });
        assert!(left.is_sorted_by(|more, less| more > less), "{left:?}");
    }
}
