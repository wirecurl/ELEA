//! Bringing the store up to date with the server, a page at a time.

use std::collections::HashMap;

use elea_protocol::SyncPage;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{Client, Error, code};
use crate::edits::Settings;
use crate::stay::Stay;
use crate::store::Store;

/// Rows per page: few requests for a first sync of a large library, and a short transaction for each page.
pub(crate) const PAGE_ROWS: u32 = 500;

/// A page of the sync with the edits of its assets as they came, since the types leave out what a later version added.
#[derive(Debug)]
pub(crate) struct SyncedPage {
    pub rows: SyncPage,
    pub edits: HashMap<Uuid, Settings>,
}

impl SyncedPage {
    pub fn read(json: &[u8]) -> serde_json::Result<Self> {
        #[derive(Deserialize)]
        struct Page {
            assets: Vec<Asset>,
        }
        #[derive(Deserialize)]
        struct Asset {
            id: Uuid,
            edit: Option<Edit>,
        }
        #[derive(Deserialize)]
        struct Edit {
            settings: Value,
            style: Option<Value>,
        }
        let page: Page = serde_json::from_slice(json)?;
        let edit = |Asset { id, edit }: Asset| {
            let Edit { settings, style } = edit?;
            Some((id, Settings::with_style(settings, style)?))
        };
        Ok(Self { rows: serde_json::from_slice(json)?, edits: page.assets.into_iter().filter_map(edit).collect() })
    }
}

/// Applies every page from where the store stands to the server's latest change. Each page is applied with its cursor
/// in one transaction, so an interrupted sync goes on from the last page applied. A cursor the server can no longer
/// continue from starts a resync. Fails once the stay of the account has ended. `epoch` is what
/// [`Store::begin_refresh`] returned.
pub(crate) async fn run(client: &Client, store: &Store, stay: &Stay, epoch: i64, rows: u32) -> crate::Result<()> {
    loop {
        let state = store.sync_state()?;
        match client.sync(state.cursor.as_deref(), rows).await {
            Ok(page) => {
                stay.keep(|| store.apply_page(&page, epoch)).ok_or(crate::Error::SignedOut)??;
                if !page.rows.has_more {
                    return Ok(());
                }
            }
            // Without a cursor the server has nothing to refuse, so a second answer like this is an error.
            Err(Error::Api { status: 410, code, .. }) if code == code::RESYNC_REQUIRED && state.cursor.is_some() => {
                stay.keep(|| store.begin_resync()).ok_or(crate::Error::SignedOut)??;
            }
            Err(error) => return Err(error.into()),
        }
    }
}
