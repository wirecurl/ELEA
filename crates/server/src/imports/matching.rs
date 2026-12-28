//! Bringing together what belongs together among the files of an import, once all of them were looked through, and
//! counting it for the preview: photos with what Google says about them, edited versions with their originals, copies
//! of a photo in several folders, `.xmp` files with their photos, and what is in Elea already.
//!
//! Everything here can be done again: a matching that was interrupted starts over.

use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};

use elea_protocol::{ImportPreview, ImportReason, ImportState};
use rusqlite::Connection;
use uuid::Uuid;

use super::folders::{self, Purpose};
use super::names::{self, Description, Media};
use super::place::{TAKEOUT, is_takeout};
use super::{Stop, xmp};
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
    let mut after = Some(0);
    while let Some(from) = after {
        after = write(state, import, move |tx| Ok(db::import_entries::unmatch(tx, import, from, 500)?)).await?;
    }
    write(state, import, move |tx| Ok(db::import_entries::forget_albums(tx, import)?)).await?;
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
    pair_xmp(state, import).await?;
    write(state, import, move |tx| Ok(db::import_entries::skip_hidden(tx, import)?)).await?;
    recognise(state, import, user).await?;
    for batch in albums(&folders, takeout).chunks(BATCH) {
        let batch = batch.to_vec();
        write(state, import, move |tx| Ok(db::import_entries::record_albums(tx, import, &batch)?)).await?;
    }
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
async fn write<F, T>(state: &AppState, import: Uuid, change: F) -> Result<T, Stop>
where
    F: FnOnce(&rusqlite::Transaction<'_>) -> Result<T, Error> + Send + 'static,
    T: Send + 'static,
{
    let changed = state
        .store()
        .write(move |tx| {
            let on = db::imports::is(tx, import, ImportState::Scanning)?;
            if on { change(tx).map(Some) } else { Ok::<_, Error>(None) }
        })
        .await?;
    changed.ok_or(Stop::Asked)
}

/// Gives the photos and videos of a Takeout what Google says about them, folder by folder, and returns how many
/// descriptions no file is there for.
async fn describe(state: &AppState, import: Uuid, folders: &[Folder]) -> Result<u64, Stop> {
    let photos: HashSet<&str> =
        folders.iter().filter(|folder| is_googles(folder)).filter_map(|folder| service(&folder.directory)).collect();
    // The same photo is described in each folder it is in, so descriptions are counted by what they say.
    let hasher = RandomState::new();
    let (mut used, mut unused) = (HashSet::new(), HashSet::new());
    let mut unwritten: Vec<Match> = Vec::new();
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
            let described: Vec<_> = sidecars
                .into_iter()
                .zip(described)
                .map(|(sidecar, used)| ((sidecar.title, sidecar.taken_at), used))
                .collect();
            (matches, described)
        })
        .await
        .map_err(Error::internal)?;
        for (told, is_used) in described {
            if is_used { &mut used } else { &mut unused }.insert(hasher.hash_one(told));
        }
        // A Takeout may have thousands of folders with a photo or two.
        unwritten.extend(matches);
        while unwritten.len() >= BATCH {
            let batch = unwritten.split_off(unwritten.len() - BATCH);
            write(state, import, move |tx| Ok(db::import_entries::record_matches(tx, &batch)?)).await?;
        }
    }
    write(state, import, move |tx| Ok(db::import_entries::record_matches(tx, &unwritten)?)).await?;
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
    let descriptions: Vec<Description<'_>> =
        sidecars.iter().map(|sidecar| Description { name: &sidecar.name, title: sidecar.title.as_deref() }).collect();
    let named: Vec<Media<'_>> = media.iter().map(|found| Media { name: &found.name, video: found.video }).collect();
    let mut used = vec![false; sidecars.len()];
    let matches = names::relate(&named, &descriptions)
        .into_iter()
        .zip(media)
        .filter_map(|(related, found)| {
            let description = related.description.map(|index| {
                used[index] = true;
                sidecars[index].id
            });
            let part_of = related.part_of.map(|(index, part)| (media[index].id, part));
            let told = description.is_some() || matches!(purpose, Purpose::Archive | Purpose::Trash | Purpose::Locked);
            told.then_some(Match { id: found.id, description, purpose, part_of })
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
        // Where the last transaction stopped: at which hash and, amid its copies, their leader and the last of them.
        let (mut next, mut amid) = (0, None);
        while next < repeated.len() {
            let hashes = repeated.clone();
            (next, amid) = write(state, import, move |tx| Ok(unite_some(tx, import, &hashes, next, amid)?)).await?;
        }
    }
}

/// Changes up to [`BATCH`] copies of the files with `hashes`, from the one at `next` on.
fn unite_some(
    conn: &Connection,
    import: Uuid,
    hashes: &[String],
    mut next: usize,
    mut amid: Option<(i64, i64)>,
) -> rusqlite::Result<(usize, Option<(i64, i64)>)> {
    let mut left = BATCH;
    while let Some(sha256) = hashes.get(next) {
        let begun = match amid.take() {
            Some(begun) => Some(begun),
            None => db::import_entries::unite(conn, import, sha256)?.map(|leader| (leader, 0)),
        };
        if let Some((leader, after)) = begun {
            let copies = db::import_entries::follow(conn, import, sha256, leader, after, left)?;
            left -= copies.len();
            if left == 0 {
                return Ok((next, copies.last().map(|&last| (leader, last))));
            }
        }
        next += 1;
    }
    Ok((next, None))
}

/// Finds the photo or video each `.xmp` file goes with, folder by folder.
async fn pair_xmp(state: &AppState, import: Uuid) -> Result<(), Stop> {
    let folders =
        state.store().read(move |conn| Ok::<_, Error>(db::import_entries::xmp_folders(conn, import)?)).await?;
    for folder in folders {
        let related: Vec<_> = state
            .store()
            .read(move |conn| {
                let (media, files) = db::import_entries::xmp_folder(conn, import, &folder)?;
                let related = xmp::relate(&media, &files);
                Ok::<_, Error>(files.iter().map(|file| file.id).zip(related).collect())
            })
            .await?;
        for batch in related.chunks(BATCH) {
            let batch = batch.to_vec();
            write(state, import, move |tx| Ok(db::import_entries::record_xmp(tx, &batch)?)).await?;
        }
    }
    Ok(())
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
