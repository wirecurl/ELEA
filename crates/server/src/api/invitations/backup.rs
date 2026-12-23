//! Restoring a backup on a server nobody has an account on, for whoever holds an admin's invitation.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use elea_protocol::{Backup, BackupRestoreRequest, ErrorBody, Restore, RestoreState};

use super::{open, parse};
use crate::api::admin::snapshots;
use crate::auth::token::TokenHash;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::restore::runs;
use crate::state::AppState;
use crate::{auth, db};

#[utoipa::path(
    get,
    path = "/api/invitations/{token}/backup",
    operation_id = "show_backup",
    tag = "invitations",
    params(("token" = String, Path, description = "The token from the link of an admin's invitation")),
    responses(
        (status = OK, description = "What the server can be restored from, and how far a restore started with this \
          invitation is; the snapshots are empty from its start until it fails", body = Backup),
        (status = FORBIDDEN, description = "`forbidden`: the invitation is not an admin's", body = ErrorBody),
        (status = NOT_FOUND, description = "`invitation_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`server_in_use`: somebody has an account", body = ErrorBody),
        (status = GONE, description = "`invitation_expired` or `invitation_used`", body = ErrorBody),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<axum::Json<Backup>, Error> {
    let invitation = parse(&token)?.hash();
    let restore = state.restores().last();
    // The database that was restored does not know the invitation, but whoever started that still sees how it went.
    if state.restores().is_of(invitation) && restore.state != RestoreState::Failed {
        return Ok(axum::Json(Backup { snapshots: Vec::new(), restore }));
    }
    allowed(&state, invitation).await?;
    Ok(axum::Json(Backup { snapshots: snapshots::all(&state).await?, restore }))
}

#[utoipa::path(
    post,
    path = "/api/invitations/{token}/backup",
    operation_id = "restore_backup",
    tag = "invitations",
    params(("token" = String, Path, description = "The token from the link of an admin's invitation")),
    request_body = BackupRestoreRequest,
    responses(
        (status = ACCEPTED, description = "The restore started; the `GET` says how far it is", body = Restore),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`: the invitation is not an admin's; or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`invitation_not_found` or `snapshot_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`server_in_use`: somebody has an account; or `restore_running`", body = ErrorBody),
        (status = GONE, description = "`invitation_expired` or `invitation_used`", body = ErrorBody),
    )
)]
pub(super) async fn restore(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(body): Json<BackupRestoreRequest>,
) -> Result<(StatusCode, axum::Json<Restore>), Error> {
    if auth::is_cross_site(&headers, state.config().public_url.as_ref()) {
        return Err(Error::origin_not_allowed());
    }
    let invitation = parse(&token)?.hash();
    allowed(&state, invitation).await?;
    let restore = runs::restore_backup(&state, &body.snapshot, body.without_missing, invitation).await?;
    Ok((StatusCode::ACCEPTED, axum::Json(restore)))
}

/// Lets an open invitation of an admin through while nobody has an account.
async fn allowed(state: &AppState, invitation: TokenHash) -> Result<(), Error> {
    let now = db::now();
    let (found, in_use) = state
        .store()
        .read(move |conn| Ok::<_, Error>((db::invitations::find(conn, invitation, now)?, db::users::any(conn)?)))
        .await?;
    let (_, is_admin) = open(found)?;
    if !is_admin {
        return Err(Error::forbidden());
    }
    if in_use {
        return Err(Error::conflict("server_in_use", "somebody has an account on this server already"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
