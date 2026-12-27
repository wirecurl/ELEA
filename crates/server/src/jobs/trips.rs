//! Looks for trips in what each user sees, for those in whose library something changed since it did.

use elea_protocol::LibraryMember;

use super::JobError;
use crate::error::Error;
use crate::state::AppState;
use crate::{db, trips};

pub(crate) async fn run(state: &AppState) -> Result<(), JobError> {
    for LibraryMember { id: user, .. } in state.store().read(|conn| Ok::<_, Error>(db::users::names(conn)?)).await? {
        let Some(seen) = state.store().read(move |conn| Ok::<_, Error>(db::trips::seen(conn, user)?)).await? else {
            continue;
        };
        let (seen, found) = tokio::task::spawn_blocking(move || {
            let found = trips::find(&seen.people, &seen.places);
            (seen, found)
        })
        .await?;
        state.change(move |tx| Ok::<_, Error>(db::trips::settle(tx, user, &seen, &found)?)).await?;
    }
    Ok(())
}
