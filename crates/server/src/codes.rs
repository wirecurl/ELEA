//! QR codes in photos, which `elea-ml` reads. What one says is only ever stored and shown: nothing here follows it.

use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::time::Duration;

use elea_media::{Confine, Share};
use elea_ml_protocol::{Call, MAX_CODE_CHARACTERS, MAX_CODES};
use serde::{Deserialize, Serialize};

use crate::ml::{Failure, Worker};

/// Stored with the codes of every photo; photos another reader looked at are read again.
pub const READER: &str = "rxing-0.9-v1";

/// A preview takes 0.05 s on a desktop computer, and 0.2 s where processors are slow.
const TIMEOUT: Duration = Duration::from_secs(30);
/// More than ten times what a preview takes.
const SHARE: Share = Share { memory: Some(1024 * 1024 * 1024), nice: 19, first_to_go: false };

/// A QR code in a photo, as it is stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Code {
    pub text: String,
    /// In fractions of the untouched photo, from its upper left corner on clockwise.
    pub corners: [[f64; 2]; 4],
}

/// The process that reads codes. It is another one than that of the models: a photo made to crash it or to keep it
/// busy interrupts no search.
#[derive(Debug)]
pub struct CodeReader {
    worker: Worker,
}

impl CodeReader {
    /// Runs `program`, the `elea-ml` binary, which reads nothing but what is in `derived_dir`.
    #[must_use]
    pub fn new(program: PathBuf, confine: Confine, derived_dir: PathBuf) -> Self {
        Self { worker: Worker::new(program, NonZeroUsize::MIN, confine, derived_dir, SHARE) }
    }

    /// Why `elea-ml` last failed, until it works again.
    pub(crate) fn runtime_error(&self) -> Option<String> {
        self.worker.last_error()
    }

    /// The codes in the upright JPEG at `image`.
    pub(crate) async fn read(&self, image: PathBuf) -> Result<Vec<Code>, Failure> {
        let codes = self.worker.read_codes(Call::ReadCodes { image }, TIMEOUT).await?;
        if codes.len() > MAX_CODES || codes.iter().any(|code| code.text.chars().count() > MAX_CODE_CHARACTERS) {
            return Err(Failure::Runtime("it answered with more than a photo has".to_owned()));
        }
        Ok(codes
            .into_iter()
            .map(|code| Code { text: code.text, corners: code.corners.map(|corner| corner.map(crate::ml::rounded)) })
            .collect())
    }

    /// Kills `elea-ml` as a crash would.
    #[cfg(test)]
    pub fn crash_for_test(&self) {
        self.worker.crash_for_test();
    }
}
