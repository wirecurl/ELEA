//! Finding the asset an incoming file belongs to, inside the write transaction so that concurrent uploads see each
//! other.
//!
//! In order: the asset the caller names, or a known key of one the uploader sees (add the file unless it has its bytes);
//! the same bytes in an asset the uploader sees (return it); the other half of a camera pair or Live Photo among the
//! uploader's own assets (add the file); else a new asset in the library the contribution rules choose. Every key given
//! is recorded unless it names another asset already.

use elea_media::MediaKind;
use elea_protocol::{LibraryKind, ResourceRole};
use rusqlite::Connection;
use uuid::Uuid;

use super::{Outcome, Told, Uploader};
use crate::db;
use crate::db::keys::Key;
use crate::db::resources::ResourceFacts;
use crate::error::Error;
use crate::jobs::{self, Job, Priority};
use crate::storage::Sha256;

#[derive(Debug)]
pub(super) struct Incoming {
    pub uploader: Uploader,
    pub sha256: Sha256,
    pub size: u64,
    pub resource: ResourceFacts,
    /// Whether it is a sidecar with only the beginning of its caption.
    pub caption_cut: bool,
    /// The asset the file is for, when that is known already.
    pub to: Option<Uuid>,
    pub keys: Vec<Key>,
    pub library: Option<LibraryKind>,
    /// Who sent it, if a guest did. It then becomes an asset of its own and pairs with nothing.
    pub guest_name: Option<String>,
    pub priority: Priority,
    pub now: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Placement {
    pub asset: Uuid,
    pub outcome: Outcome,
    pub told: Told,
    pub derive_queued: bool,
}

pub(super) fn place(conn: &Connection, incoming: &Incoming) -> Result<Placement, Error> {
    let Incoming { uploader, sha256, size, resource, keys, now, .. } = incoming;
    let user = uploader.user;
    db::assets::insert_blob(conn, *sha256, *size, *now)?;
    db::blob_checks::repaired(conn, *sha256, *now)?;
    db::deleted_files::forget(conn, user, *sha256)?;

    let known = match incoming.to {
        Some(asset) => Some(asset),
        None => by_key(conn, user, keys)?,
    };
    if let Some(asset) = known {
        if db::resources::has_blob(conn, asset, *sha256)? {
            return finish(conn, incoming, asset, Outcome::AlreadyPresent);
        }
        db::resources::insert(conn, asset, *sha256, resource, resource.role, *now)?;
        return finish(conn, incoming, asset, Outcome::Extended);
    }
    if let Some(asset) = db::resources::asset_with_blob(conn, user, *sha256)? {
        return finish(conn, incoming, asset, Outcome::AlreadyPresent);
    }
    if incoming.guest_name.is_none()
        && let Some(asset) = pair(conn, user, *sha256, resource, *now)?
    {
        return finish(conn, incoming, asset, Outcome::Extended);
    }
    if !matches!(resource.role, ResourceRole::Photo | ResourceRole::Video) && keys.is_empty() {
        return Err(Error::bad_request(
            "asset_key_required",
            "a file that cannot stand as an asset of its own needs a key of the asset it belongs to",
        ));
    }
    let media = resource.media.as_ref();
    let kind = media.map_or_else(|| kind_of_role(resource.role), |media| media.kind);
    let camera_photo = resource
        .camera_report
        .unwrap_or_else(|| media.is_some_and(|media| media.camera_make.is_some() || media.camera_model.is_some()));
    let captured = media.and_then(|media| media.capture).map(|capture| capture.local).or(resource.client_created_at);
    let library = match incoming.library {
        Some(LibraryKind::Personal) => db::libraries::personal(conn, user)?,
        Some(LibraryKind::Shared) => db::libraries::shared_of_member(conn, user)?,
        None => db::assets::target_library(conn, user, captured, camera_photo)?,
    };
    let asset = db::assets::create(conn, library, user, kind, *now)?;
    if let Some(name) = &incoming.guest_name {
        db::assets::set_guest_name(conn, asset, name)?;
    }
    db::resources::insert(conn, asset, *sha256, resource, resource.role, *now)?;
    finish(conn, incoming, asset, Outcome::Created)
}

/// The first key, in the order given, that names an asset the uploader sees. A key of an asset they cannot see is
/// ignored, so no upload reveals or touches another user's asset.
fn by_key(conn: &Connection, user: Uuid, keys: &[Key]) -> Result<Option<Uuid>, Error> {
    for key in keys {
        if let Some((asset, true)) = db::keys::find(conn, user, key)? {
            return Ok(Some(asset));
        }
    }
    Ok(None)
}

/// Adds the file to the uploader's asset it pairs with, if exactly one does, and returns that asset.
fn pair(
    conn: &Connection,
    user: Uuid,
    sha256: Sha256,
    resource: &ResourceFacts,
    now: i64,
) -> Result<Option<Uuid>, Error> {
    let Some(media) = &resource.media else {
        return Ok(None);
    };
    if !matches!(resource.role, ResourceRole::Photo | ResourceRole::Video) {
        return Ok(None);
    }
    if let Some(content_id) = &media.content_id
        && let [asset] = db::resources::live_photo_candidates(conn, user, content_id, media.kind)?[..]
    {
        let role = match media.kind {
            MediaKind::Image => {
                db::resources::change_role(
                    conn,
                    asset,
                    ResourceRole::Video,
                    ResourceRole::PairedVideo,
                    MediaKind::Video,
                )?;
                ResourceRole::Photo
            }
            MediaKind::Video => ResourceRole::PairedVideo,
        };
        db::resources::insert(conn, asset, sha256, resource, role, now)?;
        return Ok(Some(asset));
    }
    if resource.role == ResourceRole::Photo
        && let [asset] = db::resources::camera_pair_candidates(conn, user, media)?[..]
    {
        let role = if media.camera_raw {
            ResourceRole::AlternatePhoto
        } else {
            db::resources::demote_raw_photos(conn, asset)?;
            ResourceRole::Photo
        };
        db::resources::insert(conn, asset, sha256, resource, role, now)?;
        return Ok(Some(asset));
    }
    Ok(None)
}

/// Records the keys and, when a file was added, updates the asset, its burst stack and its derived files.
fn finish(conn: &Connection, incoming: &Incoming, asset: Uuid, outcome: Outcome) -> Result<Placement, Error> {
    let mut recorded = false;
    for key in &incoming.keys {
        recorded |= db::keys::record(conn, asset, key, incoming.now)?;
    }
    let mut derive_queued = false;
    let mut told = Told::default();
    if outcome == Outcome::AlreadyPresent {
        if recorded {
            db::assets::touch(conn, asset)?;
        }
    } else {
        let news = db::sidecars::settle(conn, asset)?;
        if incoming.resource.sidecar.is_some() {
            told = Told { news: news.labels || news.caption, caption_cut: news.caption && incoming.caption_cut };
        }
        let refreshed = db::assets::refresh(conn, asset)?;
        if let Some(old) = refreshed.old_burst.as_ref().filter(|old| refreshed.new_burst.as_ref() != Some(*old)) {
            db::stacks::restack_burst(conn, refreshed.library, old, incoming.now)?;
        }
        if let Some(new) = &refreshed.new_burst {
            db::stacks::restack_burst(conn, refreshed.library, new, incoming.now)?;
        }
        if refreshed.visible && incoming.resource.media.is_some() {
            jobs::enqueue_derived(conn, asset, incoming.priority)?;
            jobs::enqueue(conn, &Job::FindPlaces, incoming.priority)?;
            derive_queued = true;
        }
    }
    Ok(Placement { asset, outcome, told, derive_queued })
}

/// The kind of an asset that so far has only a file without metadata; it is set from the primary resource later.
fn kind_of_role(role: ResourceRole) -> MediaKind {
    super::expected_kind(role).unwrap_or(MediaKind::Image)
}
