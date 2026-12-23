//! When assets were taken, as corrections start from it.

use rusqlite::OptionalExtension;

use super::Store;
use crate::{Result, lock};

/// Which of some assets have a capture time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CaptureSpan {
    /// By their local time, the earliest first.
    pub dated: Vec<i64>,
    /// Whether their offsets from UTC agree, taking an unknown one for none.
    pub one_offset: bool,
}

impl Store {
    pub fn capture_span(&self, keys: &[i64]) -> Result<CaptureSpan> {
        let connection = lock(&self.reader);
        let mut statement = connection.prepare_cached(
            "SELECT taken_at + utc_offset, taken_nanos, utc_offset FROM assets WHERE key = ?1 AND is_dated = 1",
        )?;
        let mut dated: Vec<((i64, u32), i64, i64)> = Vec::with_capacity(keys.len());
        for &key in keys {
            let found =
                statement.query_row([key], |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?, key))).optional()?;
            dated.extend(found);
        }
        dated.sort_by_key(|&(local, ..)| local);
        Ok(CaptureSpan {
            one_offset: dated.windows(2).all(|pair| pair[0].1 == pair[1].1),
            dated: dated.into_iter().map(|(.., key)| key).collect(),
        })
    }
}
