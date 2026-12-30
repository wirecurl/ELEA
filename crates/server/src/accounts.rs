//! Account operations used by more than one entry point.

use std::time::Duration;

use uuid::Uuid;

use crate::auth::token::Token;
use crate::config::PublicUrl;
use crate::db;
use crate::error::Error;
use crate::store::{self, Store};

/// How long an invitation stays valid unless the admin chooses otherwise.
pub const DEFAULT_INVITATION_HOURS: u32 = 7 * 24;

/// A new invitation. The token appears only here and in the link; the database keeps its hash.
#[derive(Debug)]
pub struct IssuedInvitation {
    pub id: Uuid,
    pub token: Token,
    pub expires_at: i64,
}

pub async fn issue_invitation(
    store: &Store,
    is_admin: bool,
    created_by: Option<Uuid>,
    hours: u32,
) -> Result<IssuedInvitation, Error> {
    let token = Token::generate().map_err(Error::internal)?;
    let hash = token.hash();
    let now = db::now();
    let expires_at = now + i64::from(hours) * 3600;
    let id = store
        .write(move |tx| Ok::<_, Error>(db::invitations::create(tx, hash, is_admin, created_by, now, expires_at)?))
        .await?;
    Ok(IssuedInvitation { id, token, expires_at })
}

/// Creates an admin invitation for `elea-server invite-admin` and returns its link. The server beside may write one
/// transaction after the other, as it does when it starts, so the command waits up to `patience` for its turn.
pub async fn invite_admin(
    public_url: &PublicUrl,
    store: &Store,
    patience: Duration,
) -> Result<String, Box<dyn std::error::Error>> {
    match issue_invitation(&store.with_patience(patience), true, None, DEFAULT_INVITATION_HOURS).await {
        Ok(invitation) => Ok(public_url.invitation_url(&invitation.token)),
        Err(Error::Internal(cause)) if cause.downcast_ref().is_some_and(store::Error::is_busy) => {
            Err("the server is busy writing to the database; try again in a moment".into())
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use axum::http::{Method, StatusCode};
    use rusqlite::{Connection, TransactionBehavior};
    use serde_json::json;

    use super::invite_admin;
    use crate::config::PublicUrl;
    use crate::testing::{TestApp, request};

    #[tokio::test]
    async fn invite_admin_prints_a_link_to_an_admin_invitation() {
        let app = TestApp::new();
        let public_url = PublicUrl::parse("https://photos.example.org/").expect("URL");

        let link = invite_admin(&public_url, app.store(), Duration::from_secs(5)).await.expect("invitation");

        let token = link.strip_prefix("https://photos.example.org/invite/").expect("the link's prefix");
        let response = app.send(request(Method::GET, &format!("/api/invitations/{token}")).empty()).await;
        assert_eq!((response.status, response.json()), (StatusCode::OK, json!({ "admin": true, "first": true })));
        assert_eq!(
            app.query_i64("SELECT expires_at - created_at FROM invitations WHERE created_by IS NULL", []).await,
            7 * 86400
        );
    }

    #[tokio::test]
    async fn invite_admin_waits_for_the_server_that_writes_and_says_when_it_waited_in_vain() {
        let app = TestApp::new();
        let public_url = PublicUrl::parse("https://photos.example.org/").expect("URL");
        let mut server = Connection::open(app.store().path()).expect("open");
        let writing = server.transaction_with_behavior(TransactionBehavior::Immediate).expect("the lock");

        let asked = Instant::now();
        let error = invite_admin(&public_url, app.store(), Duration::from_millis(50)).await.expect_err("busy");

        assert_eq!(error.to_string(), "the server is busy writing to the database; try again in a moment");
        assert!(asked.elapsed() < Duration::from_secs(4), "it waits as long as it is told, not as a server does");

        let (invited, ()) = tokio::join!(invite_admin(&public_url, app.store(), Duration::from_secs(30)), async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            drop(writing);
        });
        invited.expect("an invitation once the server is done");
        assert_eq!(app.query_i64("SELECT count(*) FROM invitations", []).await, 1);
    }

    #[tokio::test]
    async fn invite_admin_gets_its_turn_between_the_transactions_of_a_server_that_goes_on_writing() {
        let app = TestApp::new();
        let public_url = PublicUrl::parse("https://photos.example.org/").expect("URL");
        let mut server = Connection::open(app.store().path()).expect("open");
        server.busy_timeout(Duration::from_secs(30)).expect("the timeout");
        let is_over = Arc::new(AtomicBool::new(false));
        let writes = thread::spawn({
            let is_over = Arc::clone(&is_over);
            move || {
                while !is_over.load(Ordering::Relaxed) {
                    let writing = server.transaction_with_behavior(TransactionBehavior::Immediate).expect("the lock");
                    thread::sleep(Duration::from_millis(100));
                    drop(writing);
                    // As long as a server takes between two of its transactions.
                    thread::sleep(Duration::from_micros(200));
                }
            }
        });

        let invited = invite_admin(&public_url, app.store(), Duration::from_secs(5)).await;

        is_over.store(true, Ordering::Relaxed);
        writes.join().expect("the writes");
        invited.expect("an invitation while the server goes on");
    }
}
