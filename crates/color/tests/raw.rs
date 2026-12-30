//! What the light on the sensor is good for, on photos made up here.

use elea_color::{FullMap, FullSurvey, MOST_LIGHT, coded, uncoded};

#[test]
fn eight_bits_hold_all_light() {
    assert!(coded(0.0).abs() < 1e-12);
    assert!((coded(MOST_LIGHT) - 1.0).abs() < 1e-12);
    assert!((coded(2.0 * MOST_LIGHT) - 1.0).abs() < 1e-12);
    for step in 0..255_u8 {
        let [here, next] = [step, step + 1].map(|step| uncoded(f64::from(step) / 255.0));
        assert!((coded(here) * 255.0 - f64::from(step)).abs() < 1e-9);
        assert!(next - here < 0.03 * (here + 1.0 / 256.0), "{step}: {here} {next}");
    }
}

const SIZE: (u32, u32) = (300, 200);

fn map(photo: &[[f32; 3]], size: (u32, u32), full: [f32; 3]) -> FullMap {
    let mut survey = FullSurvey::new(size, full);
    for light in photo {
        survey.add(*light);
    }
    survey.map()
}

fn filled(photo: &[[f32; 3]], size: (u32, u32), full: [f32; 3]) -> Vec<[f32; 3]> {
    let map = map(photo, size, full);
    let mut photo = photo.to_vec();
    for (row, light) in photo.chunks_mut(size.0 as usize).enumerate() {
        map.fill(row, size.1 as usize, light);
    }
    photo
}

/// A light in the middle that fades to the rim, of one colour.
fn glow(color: [f32; 3], most: f32) -> Vec<[f32; 3]> {
    let place = |index: u32| {
        let [x, y] = [index % SIZE.0, index / SIZE.0].map(|at| f32::from(u16::try_from(at).expect("small")));
        let far = ((x - 150.0) / 60.0).powi(2) + ((y - 100.0) / 60.0).powi(2);
        color.map(|channel| channel * most * (-far).exp())
    };
    (0..SIZE.0 * SIZE.1).map(place).collect()
}

#[test]
fn what_filled_the_sensor_gets_the_colour_around_it() {
    let full = [1.0, 0.8, 0.9];
    for color in [[1.0, 0.6, 0.35], [0.7, 0.85, 1.0], [0.9, 0.9, 0.9]] {
        let light = glow(color, 2.0);
        let cut: Vec<[f32; 3]> =
            light.iter().map(|light| [0, 1, 2].map(|channel| light[channel].min(full[channel]))).collect();
        let mut open = 0;
        for ((is, cut), light) in filled(&cut, SIZE, full).iter().zip(&cut).zip(&light) {
            assert!((0..3).all(|channel| is[channel] >= cut[channel] * 0.999), "{cut:?} became {is:?}");
            let shut = (0..3).filter(|channel| light[*channel] >= full[*channel]).count();
            if shut < 3 {
                open += 1;
                let far = (0..3).map(|channel| (is[channel] / light[channel]).log2().abs()).fold(0.0, f32::max);
                assert!(far < 0.15 || light[1] < 1e-3, "{light:?} became {is:?}");
            }
        }
        assert!(open > 1000);
    }
}

#[test]
fn what_did_not_fill_the_sensor_stays_as_it_is() {
    let photo = glow([0.8, 0.6, 0.5], 1.0);
    assert_eq!(filled(&photo, SIZE, [1.0; 3]), photo);
}

#[test]
fn a_photo_all_full_is_white() {
    let full = [1.0, 0.8, 0.9];
    for size in [(1, 1), (7, 3)] {
        for light in filled(&vec![full; (size.0 * size.1) as usize], size, full) {
            assert!(light.iter().all(|channel| (channel - 1.0).abs() < 1e-3), "{light:?}");
        }
    }
}

#[test]
fn light_that_cannot_be_fills_nothing_with_nonsense() {
    // One channel says nothing, as with a broken file, and one holds more than it can.
    let photo = vec![[1.0, 0.0, 0.0], [0.0, 5.0, 0.0], [0.0; 3], [1.0, 1.0, 0.0]];
    let most = 5.0;
    for light in filled(&photo, (2, 2), [1.0; 3]) {
        assert!(light.iter().all(|channel| (0.0..=most).contains(channel)), "{light:?}");
    }
}
