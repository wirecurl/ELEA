//! What spots may be, what they make of photos and where their patches come from, and the same for red eyes.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in small pictures, and colours"
)]

#[path = "../../../color/tests/scene/mod.rs"]
mod scene;

mod cases;
mod eyes;
mod face;
mod find;
mod heal;
mod limits;
mod made;
mod outline;
mod parts;
mod redraw;
