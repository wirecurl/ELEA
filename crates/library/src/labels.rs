//! The stars and keywords of photos, for every member of their library.

use elea_protocol::Keyword;

use crate::model::{LabelShares, Labels};
use crate::store::{Relabelled, Relabelling};
use crate::{Error, Library, MAX_COMMAND_ASSETS, Result};

/// What to change about the stars and keywords of assets. What it does not name stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelChange {
    /// So many for all, 0 for none.
    pub stars: Option<u8>,
    pub add: Vec<String>,
    pub remove: Vec<String>,
}

/// Assets that have other stars or keywords than before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelsChanged {
    pub count: usize,
    /// Gives each back what it had when it is handed to [`Library::undo_labels`]. To be kept as it is; empty when there
    /// is nothing to undo.
    pub undo: String,
}

/// What came of [`Library::undo_labels`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LabelsRestored {
    /// How many assets have again what they had.
    pub back: usize,
    /// How many were changed since or are gone, and stay as they are.
    pub kept: usize,
}

impl Library {
    /// The stars and keywords of an asset; `None` for one that is not in the user's libraries and on a server that has
    /// none.
    pub fn labels(&self, key: i64) -> Result<Option<Labels>> {
        self.inner.store.labels(key)
    }

    /// Whether the server has stars and keywords, as far as it has told.
    pub fn tells_labels(&self) -> Result<bool> {
        self.inner.store.tells_labels()
    }

    /// The keywords of what the timeline shows from every library, the usual ones first.
    pub fn keywords(&self) -> Result<Vec<String>> {
        self.inner.store.keywords()
    }

    /// Gives an asset 1 to 5 stars, or takes them away.
    pub fn rate(&self, key: i64, stars: Option<u8>) -> Result<()> {
        self.keep_decision(|| self.inner.store.rate(key, stars))
    }

    /// Says whether a keyword belongs to an asset.
    pub fn label(&self, key: i64, keyword: &str, belongs: bool) -> Result<()> {
        let keyword = Keyword::new(keyword).ok_or(Error::Unsupported)?;
        self.keep_decision(|| self.inner.store.label(key, &keyword, belongs))
    }

    /// What the assets among `keys` that are in the user's libraries and not in the trash have.
    pub fn label_shares(&self, keys: &[i64]) -> Result<LabelShares> {
        self.inner.store.label_shares(keys)
    }

    /// Changes the stars and keywords of the same assets.
    pub fn relabel(&self, keys: &[i64], change: &LabelChange) -> Result<LabelsChanged> {
        let named = |names: &[String]| {
            names.iter().map(|name| Keyword::new(name).ok_or(Error::Unsupported)).collect::<Result<Vec<_>>>()
        };
        let change = Relabelling { stars: change.stars, add: named(&change.add)?, remove: named(&change.remove)? };
        let changed = self.keep_decision(|| self.inner.store.relabel(keys, &change, MAX_COMMAND_ASSETS))?;
        if changed.is_empty() {
            return Ok(LabelsChanged::default());
        }
        let undo =
            serde_json::to_string(&changed).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        Ok(LabelsChanged { count: changed.iter().map(|changed| changed.ids.len()).sum(), undo })
    }

    /// Gives each asset back the stars and keywords it had, unless somebody changed them since.
    pub fn undo_labels(&self, undo: &str) -> Result<LabelsRestored> {
        // Made by this library a moment ago, so one it cannot read is none.
        let changed: Vec<Relabelled> = serde_json::from_str(undo).map_err(|_| Error::Unsupported)?;
        self.keep_decision(|| self.inner.store.undo_labels(&changed, MAX_COMMAND_ASSETS))
    }
}
