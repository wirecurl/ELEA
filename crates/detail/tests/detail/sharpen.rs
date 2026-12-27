//! Sharpening.

use elea_detail::Amounts;

use crate::made::{NOTHING, Picture, grain, light, red};

const SHARP: Amounts = Amounts { sharpness: 60.0, ..NOTHING };

/// From dark to bright over some pixels, in a colour.
fn soft_edge(width: f64) -> Picture {
    Picture::new((80, 40), |column, _| {
        let part = 0.5 + 0.5 * ((column as f64 - 39.5) / width).tanh();
        [60.0 + 150.0 * part, 50.0 + 90.0 * part, 40.0 + 60.0 * part]
    })
}

fn steepest(photo: &Picture) -> f64 {
    (1..photo.width).map(|column| light(photo.at(column, 20)) - light(photo.at(column - 1, 20))).fold(0.0, f64::max)
}

#[test]
fn an_edge_gets_steeper_and_more_so_with_more() {
    let photo = soft_edge(1.5);
    let steep = [0.0, 25.0, 60.0, 100.0].map(|sharpness| {
        if sharpness > 0.0 { steepest(&photo.drawn(&Amounts { sharpness, ..SHARP })) } else { steepest(&photo) }
    });
    assert!(steep.is_sorted_by(|less, more| 1.03 * less < *more), "{steep:.1?}");
}

#[test]
fn a_soft_edge_needs_a_wide_radius() {
    let photo = soft_edge(4.0);
    let steep = [0.5, 1.0, 3.0].map(|radius| steepest(&photo.drawn(&Amounts { radius, protection: 0.0, ..SHARP })));
    assert!(steep.is_sorted_by(|less, more| 1.03 * less < *more), "{steep:.1?}");
}

#[test]
fn edges_get_no_halo() {
    let photo = Picture::new((80, 40), |column, _| if column < 40 { [50.0; 3] } else { [200.0; 3] });
    let drawn = photo.drawn(&Amounts { sharpness: 100.0, radius: 3.0, protection: 0.0, ..NOTHING });
    for column in 0..80 {
        let value = light(drawn.at(column, 20));
        // A twelfth of the edge at most, and only right beside it.
        let most = if (39..=40).contains(&column) { 0.13 * 150.0 } else { 1.01 };
        let off = (value - light(photo.at(column, 20))).abs();
        assert!(off <= most, "{column}: {off:.1}");
    }
}

#[test]
fn edges_get_no_coloured_rim() {
    let photo = soft_edge(1.0);
    let drawn = photo.drawn(&Amounts { sharpness: 100.0, ..SHARP });
    for column in 0..80 {
        let (before, after) = (red(photo.at(column, 20)), red(drawn.at(column, 20)));
        assert!((before - after).abs() < 0.02, "{column}: {before:.2} and {after:.2}");
    }
}

#[test]
fn protection_spares_what_has_little_contrast() {
    let skin = Picture::new((96, 96), |column, row| [210.0, 160.0, 135.0].map(|value| value + grain(column, row, 0)));
    let grown = |photo: &Picture, protection: f64| {
        photo.drawn(&Amounts { protection, ..SHARP }).spread(8..88, light).1 / photo.spread(8..88, light).1
    };
    assert!(grown(&skin, 0.0) > 1.3, "{}", grown(&skin, 0.0));
    assert!(grown(&skin, 50.0) < 1.01, "{}", grown(&skin, 50.0));
    let cloth = Picture::new((96, 96), |column, row| [120.0 + 25.0 * grain(column, row, 0); 3]);
    assert!(grown(&cloth, 50.0) > 1.3, "{}", grown(&cloth, 50.0));
}

#[test]
fn a_blur_may_be_wider_than_the_picture() {
    let most = Amounts { sharpness: 100.0, radius: 3.0, protection: 0.0, ..NOTHING };
    let photo = Picture::new((3, 2), |column, row| [80.0 + 40.0 * ((column + row) % 2) as f64; 3]);
    let drawn = photo.drawn(&most);
    assert!(drawn.spread(0..3, light).1 > photo.spread(0..3, light).1);
}
