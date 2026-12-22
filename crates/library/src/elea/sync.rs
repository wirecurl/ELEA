//! Bringing the store up to date with the server, a page at a time.

use super::{Client, Error, code};
use crate::store::Store;

/// Rows per page: few requests for a first sync of a large library, and a short transaction for each page.
pub(crate) const PAGE_ROWS: u32 = 500;

/// Applies every page from where the store stands to the server's latest change. Each page is applied with its cursor
/// in one transaction, so an interrupted sync goes on from the last page applied. A cursor the server can no longer
/// continue from starts a resync.
pub(crate) async fn run(client: &Client, store: &Store, rows: u32) -> crate::Result<()> {
    let epoch = store.begin_refresh();
    loop {
        let state = store.sync_state()?;
        match client.sync(state.cursor.as_deref(), rows).await {
            Ok(page) => {
                store.apply_page(&page, epoch)?;
                if !page.has_more {
                    return Ok(());
                }
            }
            // Without a cursor the server has nothing to refuse, so a second answer like this is an error.
            Err(Error::Api { status: 410, code, .. }) if code == code::RESYNC_REQUIRED && state.cursor.is_some() => {
                store.begin_resync()?;
            }
            Err(error) => return Err(error.into()),
        }
    }
}
