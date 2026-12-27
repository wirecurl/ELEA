//! Smaller copies of a photo.

use elea_detail::Amounts;

use crate::made::{NOTHING, Picture, grain};

/// Soft bars that get narrower, with grain over them.
fn photo(strength: f64) -> Picture {
    Picture::new((256, 192), |column, row| {
        let bars = (column as f64 * column as f64 / 700.0).sin();
        [128.0 + 45.0 * bars + strength * grain(column, row, 0); 3]
    })
}

/// The copy with amounts for its size is closer to the photo with them, made smaller, than without or with those of the
/// photo itself.
#[test]
fn a_copy_shows_what_the_photo_will() {
    for (photo, amounts) in
        [(photo(0.0), Amounts { sharpness: 60.0, ..NOTHING }), (photo(12.0), Amounts { noise: 65.0, ..NOTHING })]
    {
        let copy = photo.halved();
        let wanted = photo.drawn(&amounts).halved();
        let [without, right, whole] =
            [copy.off(&wanted), copy.drawn_at(&amounts, 0.5).off(&wanted), copy.drawn(&amounts).off(&wanted)];
        assert!(right < 0.85 * without && right < 0.85 * whole, "{amounts:?}: {right:.2}, {without:.2}, {whole:.2}");
    }
}
