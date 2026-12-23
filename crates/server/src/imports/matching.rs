//! Bringing together what belongs together among the files of an import, once all of them were looked through, and
//! counting it for the preview: photos with what Google says about them, edited versions with their originals, copies
//! of a photo in several folders, and what is in Elea already.
//!
//! Everything here can be done again: a matching that was interrupted starts over.

use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};

use elea_protocol::{ImportPreview, ImportReason, ImportState};
use uuid::Uuid;

use super::Stop;
use super::folders::{self, Purpose};
use super::names::{self, Description, Media};
use super::place::{TAKEOUT, is_takeout};
use super::sidecar::Facts;
use crate::db;
use crate::db::import_entries::{Folder, Found, Match};
use crate::error::Error;
use crate::state::AppState;

/// How many rows one transaction changes, so that others get to write in between.
const BATCH: usize = 500;
/// The longest name of an album, in characters.
const MAX_TITLE: usize = 100;

/// Matches the files of the import of `user` and returns the preview.
pub async fn run(state: &AppState, import: Uuid, user: Uuid) -> Result<ImportPreview, Stop> {
    write(state, import, move |tx| Ok(db::import_entries::unmatch(tx, import)?)).await?;
    let (folders, names, broken) = state
        .store()
        .read(move |conn| {
            let (names, broken) = db::imports::archives(conn, import)?;
            Ok::<_, Error>((db::import_entries::folders(conn, import)?, names, broken))
        })
        .await?;
    let takeout = folders.iter().any(|folder| is_googles(folder) || is_takeout(&folder.directory));
    let mut without_file = 0;
    if takeout {
        without_file = describe(state, import, &folders).await?;
    }
    unite(state, import).await?;
    write(state, import, move |tx| Ok(db::import_entries::skip_hidden(tx, import)?)).await?;
    recognise(state, import, user).await?;
    let albums = albums(&folders, takeout);
    write(state, import, move |tx| Ok(db::import_entries::record_albums(tx, import, &albums)?)).await?;
    let counted =
        state.store().read(move |conn| Ok::<_, Error>(db::import_entries::preview(conn, import, takeout)?)).await?;
    Ok(ImportPreview {
        without_file,
        missing_parts: folders::missing_parts(names.iter().map(String::as_str)),
        broken_archives: broken,
        ..counted
    })
}

/// Changes the import's rows unless it was stopped.
async fn write<F>(state: &AppState, import: Uuid, change: F) -> Result<(), Stop>
where
    F: FnOnce(&rusqlite::Transaction<'_>) -> Result<(), Error> + Send + 'static,
{
    let changed = state
        .store()
        .write(move |tx| {
            let on = db::imports::is(tx, import, ImportState::Scanning)?;
            if on {
                change(tx)?;
            }
            Ok::<_, Error>(on)
        })
        .await?;
    if changed { Ok(()) } else { Err(Stop::Asked) }
}

/// Gives the photos and videos of a Takeout what Google says about them, folder by folder, and returns how many
/// descriptions no file is there for.
async fn describe(state: &AppState, import: Uuid, folders: &[Folder]) -> Result<u64, Stop> {
    let photos: HashSet<&str> =
        folders.iter().filter(|folder| is_googles(folder)).filter_map(|folder| service(&folder.directory)).collect();
    // The same photo is described in each folder it is in, so descriptions are counted by what they say.
    let hasher = RandomState::new();
    let (mut used, mut unused) = (HashSet::new(), HashSet::new());
    for folder in folders {
        let directory = folder.directory.clone();
        if folder.media > 0
            && !photos.is_empty()
            && service(&directory).is_some_and(|service| !photos.contains(service))
        {
            write(state, import, move |tx| {
                Ok(db::import_entries::skip_folder(tx, import, &directory, ImportReason::OtherService)?)
            })
            .await?;
            continue;
        }
        let purpose = folders::purpose(&directory, folder.title.as_deref());
        if folder.sidecars == 0 && !matches!(purpose, Purpose::Archive | Purpose::Trash | Purpose::Locked) {
            continue;
        }
        let (media, sidecars) = state
            .store()
            .read(move |conn| Ok::<_, Error>(db::import_entries::folder(conn, import, &directory)?))
            .await?;
        let (matches, described) = tokio::task::spawn_blocking(move || {
            let (matches, described) = relate(&media, &sidecars, purpose);
            let told = |facts: &Option<Facts>| facts.as_ref().map(|facts| (facts.title.clone(), facts.taken_at));
            let described: Vec<_> =
                sidecars.iter().zip(described).map(|(sidecar, used)| (told(&sidecar.facts), used)).collect();
            (matches, described)
        })
        .await
        .map_err(Error::internal)?;
        for (told, is_used) in described {
            if is_used { &mut used } else { &mut unused }.insert(hasher.hash_one(told));
        }
        for batch in matches.chunks(BATCH) {
            let batch = batch.to_vec();
            write(state, import, move |tx| Ok(db::import_entries::record_matches(tx, &batch)?)).await?;
        }
    }
    Ok(unused.difference(&used).count() as u64)
}

/// Whether Google Photos describes the folder or something in it.
fn is_googles(folder: &Folder) -> bool {
    folder.sidecars > 0 || folder.title.is_some()
}

/// The Google service whose folder this is, as `Takeout/Google Photos`.
fn service(directory: &str) -> Option<&str> {
    let inside = directory.strip_prefix(TAKEOUT)?.strip_prefix('/')?;
    let end = inside.find('/').unwrap_or(inside.len());
    Some(&directory[..TAKEOUT.len() + 1 + end])
}

/// What each photo and video of a folder is told by the descriptions in it, and which descriptions were used.
fn relate(media: &[Found], sidecars: &[Found], purpose: Purpose) -> (Vec<Match>, Vec<bool>) {
    let descriptions: Vec<Description<'_>> = sidecars
        .iter()
        .map(|sidecar| Description {
            name: &sidecar.name,
            title: sidecar.facts.as_ref().and_then(|facts| facts.title.as_deref()),
        })
        .collect();
    let named: Vec<Media<'_>> = media.iter().map(|found| Media { name: &found.name, video: found.video }).collect();
    let mut used = vec![false; sidecars.len()];
    let matches = names::relate(&named, &descriptions)
        .into_iter()
        .zip(media)
        .filter_map(|(related, found)| {
            let mut facts = related.description.and_then(|index| {
                used[index] = true;
                sidecars[index].facts.clone()
            });
            if matches!(purpose, Purpose::Archive | Purpose::Trash | Purpose::Locked) {
                let facts = facts.get_or_insert_default();
                facts.archived |= purpose == Purpose::Archive;
                facts.trashed |= purpose == Purpose::Trash;
                facts.locked |= purpose == Purpose::Locked;
            }
            let part_of = related.part_of.map(|(index, part)| (media[index].id, part));
            facts.is_some().then_some(Match { id: found.id, facts, part_of })
        })
        .collect();
    (matches, used)
}

/// Lets one of several files with the same bytes stand for all of them.
async fn unite(state: &AppState, import: Uuid) -> Result<(), Stop> {
    let mut after = String::new();
    loop {
        let from = after.clone();
        let repeated = state
            .store()
            .read(move |conn| Ok::<_, Error>(db::import_entries::repeated(conn, import, &from, 500)?))
            .await?;
        let Some(last) = repeated.last() else {
            return Ok(());
        };
        after.clone_from(last);
        write(state, import, move |tx| {
            for sha256 in &repeated {
                db::import_entries::unite(tx, import, sha256)?;
            }
            Ok(())
        })
        .await?;
    }
}

async fn recognise(state: &AppState, import: Uuid, user: Uuid) -> Result<(), Stop> {
    let mut after = Some(0);
    while let Some(from) = after {
        after = state
            .store()
            .write(move |tx| Ok::<_, Error>(db::import_entries::recognise(tx, import, user, from, 500)?))
            .await?;
    }
    Ok(())
}

/// The folders that become albums, each with its title: the albums of a Takeout, else every folder with photos.
fn albums(folders: &[Folder], takeout: bool) -> Vec<(String, String)> {
    folders
        .iter()
        .filter(|folder| folder.media > 0)
        .filter_map(|folder| {
            let title = if takeout {
                let title = folder.title.as_deref()?;
                (folders::purpose(&folder.directory, Some(title)) == Purpose::Album).then_some(title)?
            } else {
                ""
            };
            let title = if title.trim().is_empty() { folder.directory.rsplit('/').next()? } else { title };
            let title: String = title.chars().filter(|c| !c.is_control()).take(MAX_TITLE).collect();
            let title = title.trim();
            (!title.is_empty()).then(|| (folder.directory.clone(), title.to_owned()))
        })
        .collect()
}
