//! Account operations used by more than one entry point.

use uuid::Uuid;

use crate::auth::token::Token;
use crate::config::PublicUrl;
use crate::db;
use crate::error::Error;
use crate::store::Store;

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

/// Creates an admin invitation for `elea-server invite-admin` and returns its link.
pub async fn invite_admin(public_url: &PublicUrl, store: &Store) -> Result<String, Box<dyn std::error::Error>> {
    let invitation = issue_invitation(store, true, None, DEFAULT_INVITATION_HOURS).await?;
    Ok(public_url.invitation_url(&invitation.token))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::json;

    use super::invite_admin;
    use crate::config::PublicUrl;
    use crate::testing::{TestApp, request};

    #[tokio::test]
    async fn invite_admin_prints_a_link_to_an_admin_invitation() {
        let app = TestApp::new();
        let public_url = PublicUrl::parse("https://photos.example.org/").expect("URL");

        let link = invite_admin(&public_url, app.store()).await.expect("invitation");

        let token = link.strip_prefix("https://photos.example.org/invite/").expect("the link's prefix");
        let response = app.send(request(Method::GET, &format!("/api/invitations/{token}")).empty()).await;
        assert_eq!((response.status, response.json()), (StatusCode::OK, json!({ "admin": true, "first": true })));
        assert_eq!(
            app.query_i64("SELECT expires_at - created_at FROM invitations WHERE created_by IS NULL", []).await,
            7 * 86400
        );
    }
}
