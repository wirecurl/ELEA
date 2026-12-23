//! Bringing the store up to date with the server, a page at a time.

use super::{Client, Error, code};
use crate::stay::Stay;
use crate::store::Store;

/// Rows per page: few requests for a first sync of a large library, and a short transaction for each page.
pub(crate) const PAGE_ROWS: u32 = 500;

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
                if !page.has_more {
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
