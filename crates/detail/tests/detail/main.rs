//! What less noise and more sharpness make of pictures.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in small pictures, and colours"
)]

#[path = "../../../color/tests/scene/mod.rs"]
mod scene;

mod cases;
mod limits;
mod made;
mod noise;
mod parts;
mod scale;
mod sharpen;
