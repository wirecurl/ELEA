//! Machine-learning models: their files, and `elea-ml`, the process that runs them.

mod files;
mod worker;

pub use files::{Failure as FilesFailure, ModelFiles, Package, Spec, State};
pub use worker::{Failure, Worker};
