use axum::extract::State;
use elea_protocol::{ErrorBody, UploadConfirm, UploadConfirmed};

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::state::AppState;
use crate::storage::Sha256;

const MAX_ITEMS: usize = 200;

#[utoipa::path(
    post,
    operation_id = "confirm_uploads",
    path = "/api/uploads/confirm",
    tag = "uploads",
    security(("session" = []), ("device" = [])),
    request_body = UploadConfirm,
    responses(
        (status = OK, description = "Which of the files are safe on the server: an asset the user sees, not in the trash, has these bytes, and the original is on the disk in full. Stricter than the check before an upload, for a client about to remove its own copy", body = UploadConfirmed),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(in crate::api) async fn confirm(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<UploadConfirm>,
) -> Result<axum::Json<UploadConfirmed>, Error> {
    if body.sha256.is_empty() || body.sha256.len() > MAX_ITEMS {
        return Err(Error::invalid_request("sha256 holds 1 to 200 hashes"));
    }
    let hashes = body
        .sha256
        .iter()
        .map(|hash| hash.parse::<Sha256>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Error::invalid_request("sha256 is 64 lowercase hex digits"))?;
    let (user, storage) = (auth.user, state.storage().clone());
    let kept = state
        .store()
        .read(move |conn| {
            let mut kept = Vec::new();
            for sha256 in hashes {
                if let Some(size) = db::resources::kept_size(conn, user, sha256)? {
                    kept.push((sha256.to_string(), sha256, size));
                }
            }
            Ok::<_, Error>(kept)
        })
        .await?;
    let stored = storage.held(kept).await.map_err(Error::internal)?;
    Ok(axum::Json(UploadConfirmed { stored }))
}
