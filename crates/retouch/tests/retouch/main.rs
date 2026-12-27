//! What spots may be and what they make of photos.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in small pictures, and colours"
)]

mod heal;
mod limits;
mod made;
mod redraw;
