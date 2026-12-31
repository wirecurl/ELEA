//! Machine-learning models: their files, and `elea-ml`, the process that runs them.

mod files;
mod recipe;
mod worker;

pub use files::{Failure as FilesFailure, ModelFiles, Package, Publication, Spec, State};
pub use worker::{Failure, Worker};

/// A place in a photo to four digits, less than a pixel of a preview, which halves what storing it takes.
pub fn rounded(value: f32) -> f64 {
    (f64::from(value) * 10_000.0).round() / 10_000.0
}
