//! The stars and keywords of photos, for every member of their library.

use elea_protocol::Keyword;

use crate::model::Labels;
use crate::{Error, Library, Result};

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
}
