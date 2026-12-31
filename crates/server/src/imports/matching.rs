//! Bringing together what belongs together among the files of an import, once all of them were looked through, and
//! counting it for the preview: photos with what Google says about them, edited versions with their originals, copies
//! of a photo in several folders, `.xmp` files with their photos, and what is in Elea already.
//!
//! The parts of a Takeout may come in on different days. What earlier imports found in other parts of the same export is
//! therefore looked at as well: a photo gets the description that came before it, and [`described`] tells which photos
//! from before a description is for.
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
    let (folders, earlier, names, broken) = state
        .store()
        .read(move |conn| {
            let (mut names, broken) = db::imports::archives(conn, import)?;
            let (earlier, came_before) = db::imports::earlier_parts(conn, import, user)?;
            names.extend(came_before);
            Ok::<_, Error>((db::import_entries::folders(conn, import, &earlier)?, earlier, names, broken))
        })
        .await?;
    let takeout = folders.iter().any(|folder| is_googles(folder) || is_takeout(&folder.directory));
    let mut descriptions = Descriptions::default();
    if takeout {
        descriptions = describe(state, import, &earlier, &folders).await?;
    }
    let from_before = descriptions.from_before;
    unite(state, import).await?;
    pair_xmp(state, import).await?;
    write(state, import, move |tx| Ok(db::import_entries::skip_hidden(tx, import)?)).await?;
    recognise(state, import, user).await?;
    let mut albums = albums(&folders, takeout);
    let untitled: HashSet<String> =
        folders.into_iter().filter(|folder| !folder.is_titled).map(|folder| folder.directory).collect();
    albums = state
        .store()
        .read(move |conn| {
            let mut kept = Vec::with_capacity(albums.len());
            for (directory, title) in albums {
                // The title is that of an earlier part, and the user deleted the album it made.
                let is_over =
                    untitled.contains(&directory) && db::imported::is_album_deleted(conn, &earlier, &directory)?;
                if !is_over {
                    kept.push((directory, title));
                }
            }
            Ok::<_, Error>(kept)
        })
        .await?;
    for batch in albums.chunks(BATCH) {
        let batch = batch.to_vec();
        write(state, import, move |tx| Ok(db::import_entries::record_albums(tx, import, &batch)?)).await?;
    }
    let (counted, described_before) = state
        .store()
        .read(move |conn| {
            let mut described = 0;
            for asset in from_before {
                described += u64::from(is_there(conn, user, asset)?);
            }
            Ok::<_, Error>((db::import_entries::preview(conn, import, takeout)?, described))
        })
        .await?;
    Ok(ImportPreview {
        without_file: descriptions.without_file,
        described_before,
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

/// Whether `user` sees the asset, and not in the trash.
pub fn is_there(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    Ok(db::assets::location(conn, user, asset)?.is_some_and(|location| !location.trashed))
}

/// What became of Google's descriptions in the import.
#[derive(Debug, Default)]
struct Descriptions {
    /// How many there is no file for.
    without_file: u64,
    /// The assets from earlier imports that some are for.
    from_before: HashSet<Uuid>,
}

/// Gives the photos and videos of a Takeout what Google says about them, folder by folder.
async fn describe(state: &AppState, import: Uuid, earlier: &[Uuid], folders: &[Folder]) -> Result<Descriptions, Stop> {
    let photos: HashSet<&str> =
        folders.iter().filter(|folder| is_googles(folder)).filter_map(|folder| service(&folder.directory)).collect();
    // The same photo is described in each folder it is in, so descriptions are counted by what they say.
    let hasher = RandomState::new();
    let (mut used, mut unused) = (HashSet::new(), HashSet::new());
    let mut unwritten: Vec<Match> = Vec::new();
    let mut from_before = HashSet::new();
    for folder in folders {
        let directory = folder.directory.clone();
        if folder.media.here > 0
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
        let is_told = folder.sidecars.here > 0 || folder.media.here > 0 && folder.sidecars.earlier > 0;
        if !is_told && !matches!(purpose, Purpose::Archive | Purpose::Trash | Purpose::Locked) {
            continue;
        }
        let parts = earlier.to_vec();
        let (media, sidecars) = state
            .store()
            .read(move |conn| Ok::<_, Error>(db::import_entries::folder(conn, import, &parts, &directory)?))
            .await?;
        let (matches, before, described) = tokio::task::spawn_blocking(move || {
            let related = relate(&media, &sidecars, purpose);
            let described: Vec<_> = sidecars
                .into_iter()
                .zip(related.used)
                .filter(|(sidecar, _)| !sidecar.is_earlier)
                .map(|(sidecar, used)| ((sidecar.title, sidecar.taken_at), used))
                .collect();
            (related.matches, related.before, described)
        })
        .await
        .map_err(Error::internal)?;
        from_before.extend(before.into_iter().filter_map(|before| before.asset));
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
    Ok(Descriptions { without_file: unused.difference(&used).count() as u64, from_before })
}

/// The photos and videos of `directory` that earlier imports brought and descriptions in this one are for.
pub fn described(conn: &Connection, import: Uuid, earlier: &[Uuid], directory: &str) -> rusqlite::Result<Vec<Before>> {
    let (media, sidecars) = db::import_entries::folder(conn, import, earlier, directory)?;
    Ok(relate(&media, &sidecars, Purpose::Unknown).before)
}

/// Whether Google Photos describes the folder or something in it.
fn is_googles(folder: &Folder) -> bool {
    folder.sidecars.here + folder.sidecars.earlier > 0 || folder.title.is_some()
}

/// The Google service whose folder this is, as `Takeout/Google Photos`.
fn service(directory: &str) -> Option<&str> {
    let inside = directory.strip_prefix(TAKEOUT)?.strip_prefix('/')?;
    let end = inside.find('/').unwrap_or(inside.len());
    Some(&directory[..TAKEOUT.len() + 1 + end])
}

/// A photo or video an earlier import brought, and the description of this one that is for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Before {
    pub asset: Option<Uuid>,
    pub description: i64,
}

/// How the files of a folder belong together.
#[derive(Debug)]
struct Relations {
    /// What the photos and videos of this import are told.
    matches: Vec<Match>,
    before: Vec<Before>,
    /// Which descriptions were used.
    used: Vec<bool>,
}

fn relate(media: &[Found], sidecars: &[Found], purpose: Purpose) -> Relations {
    let descriptions: Vec<Description<'_>> =
        sidecars.iter().map(|sidecar| Description { name: &sidecar.name, title: sidecar.title.as_deref() }).collect();
    let named: Vec<Media<'_>> = media.iter().map(|found| Media { name: &found.name, video: found.video }).collect();
    let mut used = vec![false; sidecars.len()];
    let (mut matches, mut before) = (Vec::new(), Vec::new());
    for (related, found) in names::relate(&named, &descriptions).into_iter().zip(media) {
        let description = related.description.map(|index| {
            used[index] = true;
            &sidecars[index]
        });
        if found.is_earlier {
            before.extend(
                description
                    .filter(|description| !description.is_earlier)
                    .map(|description| Before { asset: found.asset, description: description.id }),
            );
            continue;
        }
        let part_of = related.part_of.map(|(index, part)| (media[index].id, part));
        if description.is_some() || matches!(purpose, Purpose::Archive | Purpose::Trash | Purpose::Locked) {
            let description = description.map(|description| description.id);
            matches.push(Match { id: found.id, description, purpose, part_of });
        }
    }
    Relations { matches, before, used }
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

/// The folders that become albums, each with its title: the albums of a Takeout, else every folder with photos. Those of
/// an album whose photos came in before its title count.
fn albums(folders: &[Folder], takeout: bool) -> Vec<(String, String)> {
    folders
        .iter()
        .filter(|folder| folder.media.here > 0 || folder.is_titled && folder.media.earlier > 0)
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
