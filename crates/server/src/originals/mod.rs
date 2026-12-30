//! Originals in a directory of their own (`ELEA_ORIGINALS_DIR`), which may lie on a network share while the database
//! stays on a local disk.
//!
//! A share can be missing, be another one than expected or stop answering. [`identity`] tells whether a directory is the
//! one the database belongs to, [`reach`] whether it answers, and [`files`] does what network file systems do
//! differently.

use std::error::Error;

use crate::config::Config;
use crate::snapshots;
use crate::storage::{self, Storage};

pub mod check;
pub mod files;
pub mod identity;
pub mod reach;

use identity::LibraryId;
use reach::{Pace, Reach};

/// Opens the originals of the server `config` describes, once they turned out to be those of its database. That is not
/// open yet, and the caller holds the lock of its directory. Blocks, for as long as a share does not answer.
pub fn open(config: &Config) -> Result<Storage, Box<dyn Error + Send + Sync>> {
    open_at(config, Pace::default())
}

/// Like [`open`], watching a directory of their own at `pace`.
pub(crate) fn open_at(config: &Config, pace: Pace) -> Result<Storage, Box<dyn Error + Send + Sync>> {
    let own = config.own_originals()?;
    let id = identity::admit(&config.data_dir, own.as_deref())?;
    let root = own.as_ref().unwrap_or(&config.data_dir);
    let storage = Storage::open(root)
        .map_err(|error| format!("cannot use {} for the originals as this user: {error}", root.display()))?;
    let Some(id) = id else { return Ok(storage) };
    storage::create_dir(&snapshots::beside(storage.originals_dir()))?;
    Ok(storage.within(identity::watch(root, id, pace)?))
}

/// The originals for a command that only reads them, beside a running server or before the first start with
/// `ELEA_ORIGINALS_DIR`. Blocks as well.
pub fn read(config: &Config) -> Result<Storage, Box<dyn Error + Send + Sync>> {
    let own = config.own_originals()?;
    identity::check(&config.data_dir, own.as_deref())?;
    let Some(root) = own else { return Ok(Storage::at(&config.data_dir)) };
    let reach = match LibraryId::in_dir(&root)? {
        Some(id) => identity::watch(&root, id, Pace::default())?,
        None => Reach::default(),
    };
    Ok(Storage::at(&root).within(reach))
}

#[cfg(test)]
mod tests;
