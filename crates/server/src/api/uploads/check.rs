use axum::extract::State;
use elea_protocol::{ErrorBody, UploadCheck, UploadCheckResult, UploadChecked, UploadFound};
use uuid::Uuid;

use crate::auth::Auth;
use crate::db;
use crate::db::keys::{Key, KeyKind};
use crate::error::Error;
use crate::extract::Json;
use crate::ingest;
use crate::state::AppState;
use crate::storage::Sha256;

/// Keeps a batch within the JSON body limit.
const MAX_ITEMS: usize = 200;
/// How long a device's last backup may be ago before another one is noted, in seconds.
const ACTIVE_FOR: i64 = 15 * 60;

#[utoipa::path(
    post,
    operation_id = "check_uploads",
    path = "/api/uploads/check",
    tag = "uploads",
    security(("session" = []), ("device" = [])),
    request_body = UploadCheck,
    responses(
        (status = OK, description = "For each file, in the order asked, whether the server holds it already: by the device's local id and role (only with a device token), or by its bytes, whose original is on the disk", body = UploadChecked),
        (status = BAD_REQUEST, description = "`invalid_request`, or `invalid_asset_key` for a malformed local id", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(in crate::api) async fn check(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<UploadCheck>,
) -> Result<axum::Json<UploadChecked>, Error> {
    if body.items.is_empty() || body.items.len() > MAX_ITEMS {
        return Err(Error::invalid_request("items holds 1 to 200 files"));
    }
    let mut items = Vec::with_capacity(body.items.len());
    for item in body.items {
        ingest::key(&item.local_id)?;
        let sha256 = item
            .sha256
            .as_deref()
            .map(str::parse::<Sha256>)
            .transpose()
            .map_err(|_| Error::invalid_request("sha256 is 64 lowercase hex digits"))?;
        items.push((item, sha256));
    }
    let (user, device, storage) = (auth.user, auth.device(), state.storage().clone());
    let now = db::now();
    let (mut items, held, noted) = state
        .store()
        .read(move |conn| {
            let noted = match device {
                Some(device) => db::device_backups::last_active(conn, device)?.is_some_and(|at| now - at < ACTIVE_FOR),
                None => true,
            };
            let mut held = Vec::new();
            let items = items
                .into_iter()
                .enumerate()
                .map(|(index, (item, sha256))| {
                    let by_key: Option<Uuid> = match device {
                        Some(device) => {
                            let key = Key {
                                kind: KeyKind::DeviceLocal,
                                scope: device.to_string(),
                                value: item.local_id.clone(),
                            };
                            match db::keys::find(conn, user, &key)? {
                                Some((asset, true)) => {
                                    db::resources::has_role(conn, asset, item.role)?.then_some(asset)
                                }
                                _ => None,
                            }
                        }
                        None => None,
                    };
                    let mut deleted = false;
                    // Also of a file its key finds, whose bytes may be others by now, as those of an edit.
                    if let Some(sha256) = sha256 {
                        deleted = by_key.is_none() && db::deleted_files::contains(conn, user, sha256)?;
                    }
                    let holds = match (sha256, by_key) {
                        (None, Some(asset)) => db::resources::only_in_role(conn, asset, item.role)?,
                        _ => sha256,
                    };
                    if let Some(holds) = holds
                        && let Some(size) = db::resources::known_size(conn, user, holds)?
                    {
                        held.push(((index, sha256.is_none().then_some(holds)), holds, size));
                    }
                    Ok(UploadCheckResult {
                        local_id: item.local_id,
                        role: item.role,
                        found: by_key.map(|_| UploadFound::Key),
                        deleted,
                        sha256: None,
                    })
                })
                .collect::<Result<Vec<_>, Error>>()?;
            Ok::<_, Error>((items, held, noted))
        })
        .await?;
    // A file the disk lost, as when a backup was restored without it, is asked for again.
    for (index, by_key) in storage.held(held).await.map_err(Error::internal)? {
        if let Some(sha256) = by_key {
            items[index].sha256 = Some(sha256.to_string());
        } else {
            items[index].found = Some(UploadFound::Sha256);
            items[index].deleted = false;
        }
    }
    if let Some(device) = device.filter(|_| !noted) {
        state.store().write(move |tx| Ok::<_, Error>(db::device_backups::active(tx, device, now)?)).await?;
    }
    Ok(axum::Json(UploadChecked { items }))
}
