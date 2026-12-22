//! Forgetting what is kept only for a while: applied commands after 30 days.

use super::JobError;
use crate::db;
use crate::error::Error;
use crate::state::AppState;

/// How long a retry of a command is recognised.
const COMMAND_DAYS: i64 = 30;
const DAY: i64 = 24 * 60 * 60;

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    let now = db::now();
    state.store().write(move |tx| Ok::<_, Error>(db::commands::prune(tx, now - COMMAND_DAYS * DAY)?)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{COMMAND_DAYS, DAY, run};
    use crate::db;
    use crate::testing::TestApp;

    #[tokio::test]
    async fn forgets_commands_older_than_thirty_days() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let now = db::now();
        for (id, applied_at) in [("old", now - COMMAND_DAYS * DAY - 1), ("recent", now - COMMAND_DAYS * DAY + 60)] {
            app.sql(
                "INSERT INTO commands (id, user_id, kind, payload_sha256, result, applied_at) VALUES (?1, ?2, 'k', 'h', '{}', ?3)",
                (id, anna.id.clone(), applied_at),
            )
            .await;
        }

        run(app.state()).await.expect("prune");

        assert_eq!(app.query_text("SELECT group_concat(id) FROM commands").await, "recent");
    }
}
