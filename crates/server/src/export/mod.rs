//! A readable copy of one library: `<target>/<YYYY>/<MM>/` by local capture time (`undated/` without one), each
//! asset's files under their original names next to each other, and a JSON sidecar per asset (`<file>.json`). A photo
//! edited here also comes as it is shown, `IMG_0001.edited.jpg` beside `IMG_0001.HEIC`, with the time, place and camera
//! the library shows, and so does the part of a trimmed video, `IMG_0002.trimmed.mp4`, with the time alone.
//!
//! The export never overwrites or deletes a file it did not write, or one that somebody changed since. A manifest,
//! `.elea-export.json` in the target, records what it wrote, so a rerun copies only what is new, keeps every name it
//! gave and moves the files of an asset whose capture month changed. The picture of an edit goes or is replaced with
//! the edit, and the part of a video with its trim. Without the manifest, a file already in place with the same bytes
//! is taken over instead of copied again. The tables of imported looks that edits use are in `looks/`, named by the
//! hash the sidecars give, and the maps of the subjects that masks are of in `subjects/`. Files of assets that left the
//! library or went to the trash stay where they are.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs::{File, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use elea_color::Cube;
use elea_media::{CopyFormat, Media};
use elea_protocol::{
    AssetTrim, Camera, Coordinates, EditHistoryEntry, EditState, Mask, PhotoEdit, ResourceRole, TrimHistoryEntry,
    VideoTrim,
};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::Offset;
use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use tempfile::TempPath;
use uuid::Uuid;

use crate::db;
use crate::db::edits::Rendering;
use crate::db::labels::{label_columns, labels};
use crate::db::trims::Download;
use crate::derived::Derived;
use crate::originals::files;
use crate::originals::reach::Away;
use crate::space::Space;
use crate::storage::{Sha256, Storage};
use crate::store::{self, Store};

pub(crate) mod names;
pub(crate) mod parts;
mod picture;
#[cfg(test)]
mod tests;

use names::Name;
use picture::Picture;

const MANIFEST: &str = ".elea-export.json";
const MANIFEST_VERSION: u32 = 1;
const UNDATED: &str = "undated";
const LOOKS: &str = "looks";
const SUBJECTS: &str = "subjects";
const TEMP_PREFIX: &str = ".elea-export-";
/// Assets read from the database at a time.
const PAGE: usize = 500;

/// The library to export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Library {
    /// The personal library of the user with this username.
    Personal(String),
    Shared,
}

impl FromStr for Library {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, &'static str> {
        match (text, text.strip_prefix("personal:")) {
            ("shared", _) => Ok(Self::Shared),
            (_, Some(username)) if !username.is_empty() => Ok(Self::Personal(username.to_owned())),
            _ => Err("a library is personal:<username> or shared"),
        }
    }
}

impl fmt::Display for Library {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Personal(username) => write!(f, "personal:{username}"),
            Self::Shared => f.write_str("shared"),
        }
    }
}

/// What an export did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Summary {
    pub assets: usize,
    pub copied: usize,
    pub linked: usize,
    pub moved: usize,
    pub unchanged: usize,
    /// Assets of an earlier export that are no longer in the library or are in the trash; their files stay.
    pub left: usize,
    /// Originals that could not be read, with their assets; those assets are incomplete in the export.
    pub missing: Vec<(Uuid, Sha256)>,
    /// Hard links were asked for, but the target is on another file system or that has none, so the files were copied.
    pub copied_instead_of_linked: bool,
}

#[derive(Debug)]
pub enum ExportError {
    UnknownLibrary(Library),
    /// The target holds the export of another library.
    OtherLibrary,
    /// The manifest in the target cannot be read.
    Manifest(String),
    Io {
        path: PathBuf,
        error: io::Error,
    },
    Database(store::Error),
    /// The share with the originals is out of reach.
    Away,
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLibrary(library) => write!(f, "there is no library {library}"),
            Self::OtherLibrary => f.write_str("the target holds the export of another library"),
            Self::Manifest(reason) => write!(f, "the export's {MANIFEST} cannot be read: {reason}"),
            Self::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Database(error) => error.fmt(f),
            Self::Away => Away.fmt(f),
        }
    }
}

impl std::error::Error for ExportError {}

impl From<Away> for ExportError {
    fn from(_: Away) -> Self {
        Self::Away
    }
}

impl From<store::Error> for ExportError {
    fn from(error: store::Error) -> Self {
        Self::Database(error)
    }
}

impl From<rusqlite::Error> for ExportError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(store::Error::from(error))
    }
}

/// Attaches the path to an I/O error.
trait AtPath<T> {
    fn at(self, path: &Path) -> Result<T, ExportError>;
}

impl<T> AtPath<T> for io::Result<T> {
    fn at(self, path: &Path) -> Result<T, ExportError> {
        self.map_err(|error| ExportError::Io { path: path.to_owned(), error })
    }
}

/// Where an export goes.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    pub dir: &'a Path,
    /// Makes hard links to the originals when the directory is on their file system.
    pub link: bool,
}

/// Exports `library` into `target`. On a file system of the server's copies stop before they take the space `space`
/// keeps for the server. Reads the database page by page, so it works beside a running server.
pub async fn export(
    store: &Store,
    storage: Storage,
    derived: Derived,
    media: Media,
    library: Library,
    target: Target<'_>,
    space: Space,
) -> Result<Summary, ExportError> {
    let (library_id, owner) = store
        .read({
            let library = library.clone();
            move |conn| Ok::<_, ExportError>(library_id(conn, &library)?)
        })
        .await?
        .ok_or(ExportError::UnknownLibrary(library))?;
    let (dir, link) = (target.dir.to_owned(), target.link);
    let reach = storage.reach().clone();
    let mut writer = blocking(move || Writer::open(&dir, storage, derived, media, library_id, link, space)).await??;
    let assets = store.read(move |conn| Ok::<_, ExportError>(assets(conn, library_id, None)?)).await?;
    for ids in assets.chunks(PAGE) {
        let ids = ids.to_vec();
        let page = store.read(move |conn| Ok::<_, ExportError>(page(conn, library_id, owner, &ids)?)).await?;
        let tables = tables_of(&page);
        // Originals nobody could look for are not missing.
        let write = blocking(move || {
            let written = page.iter().try_for_each(|asset| writer.write(asset));
            (writer, written)
        });
        let (returned, mut written) = reach.judging(write).await?;
        writer = returned;
        for sha256 in tables {
            if written.is_err() || writer.has_table(&sha256) {
                continue;
            }
            let hash = sha256.clone();
            let content = store.read(move |conn| Ok::<_, ExportError>(db::luts::find(conn, &hash)?)).await?;
            if let Some(cube) = content.as_deref().and_then(Cube::from_bytes) {
                (writer, written) = blocking(move || {
                    let written = writer.write_table(&sha256, &cube);
                    (writer, written)
                })
                .await?;
            }
        }
        if let Err(error) = written {
            // What was written so far stays recorded, so a rerun does not copy it again.
            let _ = blocking(move || writer.finish()).await;
            return Err(error);
        }
    }
    blocking(move || writer.finish()).await?
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, ExportError> {
    tokio::task::spawn_blocking(f).await.map_err(|_| ExportError::Database(store::Error::Panicked))
}

/// The library's id, and for a personal library its owner, whose albums the sidecars list. An album is known to
/// its user and those it is shared with, so an export of the shared library lists none.
fn library_id(conn: &Connection, library: &Library) -> rusqlite::Result<Option<(Uuid, Option<Uuid>)>> {
    let found = match library {
        Library::Personal(username) => conn.query_row(
            "SELECT l.id, l.owner_id FROM libraries l JOIN users u ON u.id = l.owner_id \
             WHERE l.kind = 'personal' AND u.username = ?1",
            [username],
            |row| Ok((db::uuid(row, 0)?, Some(db::uuid(row, 1)?))),
        ),
        Library::Shared => {
            conn.query_row("SELECT id FROM libraries WHERE kind = 'shared'", [], |row| Ok((db::uuid(row, 0)?, None)))
        }
    };
    found.optional()
}

/// An asset as the export writes it.
#[derive(Debug, Clone)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the asset")]
struct Asset {
    id: Uuid,
    kind: String,
    capture: Option<Capture>,
    caption: Option<String>,
    favourite: bool,
    rating: Option<u8>,
    keywords: Vec<String>,
    archived: bool,
    contributor_username: String,
    contributor_name: String,
    camera: Option<Camera>,
    location: Option<Coordinates>,
    edit: Option<Edit>,
    history: Vec<EditHistoryEntry>,
    trim: Option<Trim>,
    trims: Vec<TrimHistoryEntry>,
    /// The hashes of the tables that looks in the history use.
    tables: Vec<String>,
    /// The maps of the subjects that masks in the history are of.
    subjects: Vec<SubjectMap>,
    /// Whether a user corrected the capture time, or the location, which may mean that there is none.
    capture_corrected: bool,
    location_corrected: bool,
    /// The names of the albums of the export's user that hold it.
    albums: Vec<String>,
    /// The names of the people in it.
    people: Vec<String>,
    /// The primary resource first.
    resources: Vec<Resource>,
}

impl Asset {
    /// What the library shows instead of the original, when the server made it.
    fn made(&self) -> Option<Made<'_>> {
        let drawn = self.edit.as_ref().and_then(|edit| edit.drawn.as_ref()).map(Made::Picture);
        drawn.or_else(|| self.trim.as_ref()?.made.as_ref().map(Made::Part))
    }
}

/// A map of the subject of a photo, which the sidecar names by its hash.
#[derive(Debug, Clone)]
struct SubjectMap {
    sha256: String,
    png: Vec<u8>,
}

impl SubjectMap {
    /// Where it is in an export.
    fn path(&self) -> String {
        format!("{SUBJECTS}/{}.png", self.sha256)
    }
}

#[derive(Debug, Clone, Copy)]
enum Made<'a> {
    /// The picture of an edit.
    Picture(&'a Rendering),
    /// The part of a trimmed video.
    Part(&'a Download),
}

impl Made<'_> {
    /// About how many bytes it takes.
    fn size(self) -> u64 {
        match self {
            Self::Picture(drawn) => drawn.size,
            Self::Part(part) => part.size,
        }
    }

    /// What it is called beside the original `name`.
    fn name(self, name: &str) -> String {
        match self {
            Self::Picture(_) => names::edited(name),
            Self::Part(part) => names::trimmed(name, part.format()),
        }
    }
}

/// How the library shows a photo, whose file is the original.
#[derive(Debug, Clone)]
struct Edit {
    settings: PhotoEdit,
    state: EditState,
    /// The picture of these very settings, not one drawn before they changed.
    drawn: Option<Rendering>,
}

/// The part that the library shows of a video.
#[derive(Debug, Clone)]
struct Trim {
    shown: VideoTrim,
    state: EditState,
    /// The video of this very part.
    made: Option<Download>,
}

#[derive(Debug, Clone)]
struct Capture {
    /// The local time as seconds, as if it were UTC.
    seconds: i64,
    local: DateTime,
    offset: Option<i32>,
    source: String,
}

#[derive(Debug, Clone)]
struct Resource {
    id: Uuid,
    role: ResourceRole,
    sha256: Sha256,
    size: u64,
    original_filename: Option<String>,
    mime_type: Option<String>,
}

/// The complete assets of the library without those in the trash, in the order they were taken, and without what
/// `hidden_from` hides when that is somebody.
fn assets(conn: &Connection, library: Uuid, hidden_from: Option<Uuid>) -> rusqlite::Result<Vec<Uuid>> {
    conn.prepare(
        "SELECT id FROM assets WHERE library_id = ?1 AND trashed_at IS NULL AND primary_resource_id IS NOT NULL \
           AND id NOT IN (SELECT asset_id FROM hidden_assets WHERE user_id = ?2) \
         ORDER BY captured_local IS NULL, captured_local, captured_nanos, id",
    )?
    .query_map((library.to_string(), hidden_from.map(|user| user.to_string())), |row| db::uuid(row, 0))?
    .collect()
}

/// Those of `assets` that are still in the library and not in the trash, with the albums they are in that `album_owner`
/// made or that are shared with them.
fn page(conn: &Connection, library: Uuid, album_owner: Option<Uuid>, assets: &[Uuid]) -> rusqlite::Result<Vec<Asset>> {
    let mut statement = conn.prepare(concat!(
        "SELECT a.id, a.kind, a.captured_local, a.captured_nanos, a.captured_offset, a.capture_source, a.caption, \
           a.favourite, a.archived, u.username, u.name, p.metadata, p.id, a.latitude, a.longitude, a.altitude, \
           a.location_fixed, a.capture_fixed, ",
        label_columns!(),
        " \
         FROM assets a JOIN users u ON u.id = a.contributor_id JOIN resources p ON p.id = a.primary_resource_id \
         WHERE a.library_id = ?1 AND a.trashed_at IS NULL AND a.id = ?2",
    ))?;
    let mut read = |id: &Uuid| {
        let row = statement.query_row((library.to_string(), id.to_string()), |row| Ok((asset(row)?, row.get(12)?)));
        row.optional()
    };
    let rows =
        assets.iter().filter_map(|id| read(id).transpose()).collect::<rusqlite::Result<Vec<(Asset, String)>>>()?;
    let mut resources = conn.prepare(
        // Of several sidecars the newest is first, so that it keeps the name programs look for.
        "SELECT r.id, r.role, r.blob_sha256, b.size, r.original_filename, r.mime_type \
         FROM resources r JOIN blobs b ON b.sha256 = r.blob_sha256 LEFT JOIN sidecars s ON s.resource_id = r.id \
         WHERE r.asset_id = ?1 \
         ORDER BY r.id = ?2 DESC, s.resource_id IS NOT NULL, s.written_at DESC, iif(s.resource_id IS NULL, r.id, NULL), r.id DESC",
    )?;
    let mut people = conn.prepare(
        "SELECT DISTINCT p.name FROM faces f JOIN people p ON p.id = f.person_id \
         WHERE f.asset_id = ?1 AND p.name IS NOT NULL ORDER BY p.name",
    )?;
    let mut albums = match album_owner {
        Some(owner) => db::albums::names_holding(conn, owner, assets)?,
        None => HashMap::new(),
    };
    let mut found = Vec::with_capacity(rows.len());
    for (mut asset, primary) in rows {
        asset.edit = edit(conn, asset.id)?;
        asset.history = db::edits::history::of_asset(conn, asset.id)?.entries;
        asset.trim = trim(conn, asset.id)?;
        asset.trims = db::trims::history(conn, asset.id)?.entries;
        asset.tables = db::luts::of_asset(conn, asset.id)?;
        asset.subjects = subjects(conn, &asset)?;
        asset.albums = albums.remove(&asset.id).unwrap_or_default().into_iter().collect();
        asset.people = people.query_map([asset.id.to_string()], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        asset.resources = resources
            .query_map((asset.id.to_string(), primary), |row| {
                Ok(Resource {
                    id: db::uuid(row, 0)?,
                    role: db::resources::role(row, 1)?,
                    sha256: db::assets::sha256(row, 2)?,
                    size: db::unsigned(3, row.get(3)?)?,
                    original_filename: row.get(4)?,
                    mime_type: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        found.push(asset);
    }
    Ok(found)
}

/// The hashes of the tables that `assets` use, each once.
fn tables_of(assets: &[Asset]) -> BTreeSet<String> {
    assets.iter().flat_map(|asset| &asset.tables).cloned().collect()
}

/// Each map that the edit of the photo or one in its history names, once.
fn subjects(conn: &Connection, asset: &Asset) -> rusqlite::Result<Vec<SubjectMap>> {
    let past = asset.history.iter().flat_map(|entry| entry.steps.iter().map(|step| &step.edit).chain(&entry.edit));
    let edits = past.chain(asset.edit.as_ref().map(|edit| &edit.settings));
    let named: BTreeSet<&str> =
        edits.filter_map(|edit| Mask::subject_of(edit.masks())).map(|subject| subject.map.as_str()).collect();
    let mut found = Vec::with_capacity(named.len());
    for sha256 in named {
        if let Some(png) = db::subjects::map(conn, asset.id, sha256)? {
            found.push(SubjectMap { sha256: sha256.to_owned(), png });
        }
    }
    Ok(found)
}

fn edit(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Edit>> {
    let Some(edit) = db::edits::of_asset(conn, asset)? else { return Ok(None) };
    let drawn = if edit.state == EditState::Ready { db::edits::rendering(conn, asset)? } else { None };
    Ok(Some(Edit { settings: edit.settings, state: edit.state, drawn }))
}

fn trim(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Trim>> {
    let Some(AssetTrim { start_ms, end_ms, state, .. }) = db::trims::of_asset(conn, asset)? else { return Ok(None) };
    Ok(Some(Trim { shown: VideoTrim { start_ms, end_ms }, state, made: db::trims::download(conn, asset)? }))
}

/// The asset of a row of [`page`], without its edit, trim, albums, people and files.
fn asset(row: &Row<'_>) -> rusqlite::Result<Asset> {
    let capture = match (row.get::<_, Option<i64>>(2)?, row.get::<_, Option<i32>>(3)?, row.get(5)?) {
        (Some(seconds), Some(nanos), Some(source)) => {
            let local = Timestamp::new(seconds, nanos).map(|time| Offset::UTC.to_datetime(time)).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Integer, error.into())
            })?;
            Some(Capture { seconds, local, offset: row.get(4)?, source })
        }
        _ => None,
    };
    let (camera, in_file) = db::assets::camera_and_location(row.get(11)?);
    let (rating, keywords) = labels(row, 18)?;
    Ok(Asset {
        id: db::uuid(row, 0)?,
        kind: row.get(1)?,
        capture,
        caption: row.get(6)?,
        favourite: row.get(7)?,
        rating,
        keywords,
        archived: row.get(8)?,
        contributor_username: row.get(9)?,
        contributor_name: row.get(10)?,
        camera,
        location: db::assets::location_of(row, 13, in_file)?,
        edit: None,
        history: Vec::new(),
        trim: None,
        trims: Vec::new(),
        tables: Vec::new(),
        subjects: Vec::new(),
        capture_corrected: row.get(17)?,
        location_corrected: row.get(16)?,
        albums: Vec::new(),
        people: Vec::new(),
        resources: Vec::new(),
    })
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    version: u32,
    library: Uuid,
    assets: BTreeMap<Uuid, Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    dir: String,
    sidecar: String,
    files: BTreeMap<Uuid, Written>,
    /// The picture of the asset's edit, or the part of a trimmed video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    picture: Option<Written>,
}

impl Entry {
    fn names(&self) -> impl Iterator<Item = &String> {
        self.files.values().chain(&self.picture).map(|written| &written.name).chain([&self.sidecar])
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Written {
    name: String,
    sha256: String,
    size: u64,
    /// The [`picture::recipe`] of a picture that got all it should.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    made_from: Option<String>,
}

impl Written {
    /// Whether the file at `path` is still as it was written.
    fn is_at(&self, path: &Path) -> io::Result<bool> {
        Ok(size_of(path)? == Some(self.size) && Storage::hash_file(path)?.to_string() == self.sha256)
    }
}

/// The names in one directory of the target, lower-cased so that no two differ only in case.
#[derive(Debug, Default)]
struct Dir {
    /// Names on disk, with their spelling.
    on_disk: HashMap<String, String>,
    /// Names the manifest gives to an asset.
    reserved: HashMap<String, Uuid>,
    listed: bool,
}

struct Writer {
    target: PathBuf,
    storage: Storage,
    derived: Derived,
    media: Media,
    link: bool,
    space: Space,
    manifest: Manifest,
    dirs: HashMap<String, Dir>,
    seen: HashSet<Uuid>,
    summary: Summary,
}

impl Writer {
    fn open(
        target: &Path,
        storage: Storage,
        derived: Derived,
        media: Media,
        library: Uuid,
        link: bool,
        space: Space,
    ) -> Result<Self, ExportError> {
        std::fs::create_dir_all(target).at(target)?;
        // The media tools need absolute paths.
        let target = target.canonicalize().at(target)?;
        let path = target.join(MANIFEST);
        let manifest = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| ExportError::Manifest(error.to_string()))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Manifest { version: MANIFEST_VERSION, library, assets: BTreeMap::new() }
            }
            Err(error) => return Err(ExportError::Io { path, error }),
        };
        check(&manifest)?;
        if manifest.library != library {
            return Err(ExportError::OtherLibrary);
        }
        let mut dirs: HashMap<String, Dir> = HashMap::new();
        for (asset, entry) in &manifest.assets {
            let dir = dirs.entry(entry.dir.clone()).or_default();
            for name in entry.names() {
                dir.reserved.insert(name.to_lowercase(), *asset);
            }
        }
        let (seen, summary) = (HashSet::new(), Summary::default());
        Ok(Self { target, storage, derived, media, link, space, manifest, dirs, seen, summary })
    }

    fn write(&mut self, asset: &Asset) -> Result<(), ExportError> {
        self.seen.insert(asset.id);
        self.summary.assets += 1;
        let dir_name = month(asset.capture.as_ref());
        let dir_path = self.target.join(&dir_name);
        std::fs::create_dir_all(&dir_path).at(&dir_path)?;
        self.list(&dir_name)?;
        let previous = self.manifest.assets.get(&asset.id).cloned();
        let earlier_picture = previous.as_ref().and_then(|entry| Some((entry, entry.picture.as_ref()?)));
        let made_from = picture::recipe(asset).at(&dir_path)?;
        let (picture, copy) = self.make_picture(&dir_path, asset, made_from.as_deref(), earlier_picture)?.unzip();
        let in_dir = earlier_picture.filter(|(entry, _)| entry.dir == dir_name).map(|(_, written)| written);
        let kept = previous
            .as_ref()
            .filter(|entry| entry.dir == dir_name && asset.resources.iter().all(|r| entry.files.contains_key(&r.id)))
            .map(|entry| {
                let files: Vec<_> = asset.resources.iter().map(|r| entry.files[&r.id].name.clone()).collect();
                Placed { picture: made(asset, &files[0], picture.as_ref()), files, sidecar: entry.sidecar.clone() }
            });
        let names = match kept {
            Some(kept) if self.picture_fits(&dir_name, asset, &kept, picture.as_ref(), in_dir)? => kept,
            _ => place(asset, picture.as_ref(), |placed| {
                Ok::<_, ExportError>(
                    self.is_free(&dir_name, asset, placed)?
                        && self.picture_fits(&dir_name, asset, placed, picture.as_ref(), in_dir)?,
                )
            })?,
        };

        let mut files = BTreeMap::new();
        for (resource, name) in asset.resources.iter().zip(&names.files) {
            let earlier = previous.as_ref().and_then(|entry| Some((entry, entry.files.get(&resource.id)?)));
            if self.put(&dir_name, resource, name, earlier)? {
                let (name, sha256) = (name.clone(), resource.sha256.to_string());
                let written = Written { name, sha256, size: resource.size, made_from: None };
                files.insert(resource.id, written);
            } else {
                self.summary.missing.push((asset.id, resource.sha256));
            }
        }
        let written_picture = match (&names.picture, &picture) {
            (Some(name), Some(picture)) => {
                self.put_picture(&dir_name, name, picture, copy.flatten(), earlier_picture)?;
                Some(Written {
                    name: name.clone(),
                    sha256: picture.sha256.to_string(),
                    size: picture.size,
                    made_from: made_from.filter(|_| !picture.is_bare),
                })
            }
            _ => None,
        };
        if let Some((entry, written)) = earlier_picture {
            let kept = written_picture.as_ref().filter(|now| entry.dir == dir_name && now.name == written.name);
            if kept.is_none() {
                self.remove_picture(entry, written)?;
            }
        }
        let earlier_sidecar = previous.as_ref().map(|entry| self.target.join(&entry.dir).join(&entry.sidecar));
        self.put_sidecar(&dir_name, &names, asset, picture.as_ref(), earlier_sidecar)?;
        for map in &asset.subjects {
            self.put_beside(&self.target.join(map.path()), &map.png)?;
        }

        if let Some(entry) = &previous
            && entry.dir != dir_name
        {
            let old = self.dirs.entry(entry.dir.clone()).or_default();
            old.reserved.retain(|_, owner| *owner != asset.id);
        }
        let dir = self.dirs.entry(dir_name.clone()).or_default();
        for name in names.all() {
            dir.reserved.insert(name.to_lowercase(), asset.id);
        }
        let entry = Entry { dir: dir_name, sidecar: names.sidecar, files, picture: written_picture };
        self.manifest.assets.insert(asset.id, entry);
        Ok(())
    }

    /// The picture of the asset's edit, or the part of a trimmed video, with a new copy of it unless the one of the
    /// last export, made of the same, is still there. `None` when it was not drawn or is gone.
    fn make_picture(
        &self,
        dir: &Path,
        asset: &Asset,
        made_from: Option<&str>,
        earlier: Option<(&Entry, &Written)>,
    ) -> Result<Option<(Picture, Option<TempPath>)>, ExportError> {
        let Some(made) = asset.made() else { return Ok(None) };
        if let Some((entry, written)) = earlier
            && written.made_from.as_deref() == made_from
            && let Ok(sha256) = written.sha256.parse()
        {
            let path = self.target.join(&entry.dir).join(&written.name);
            if size_of(&path).at(&path)? == Some(written.size) {
                return Ok(Some((Picture { sha256, size: written.size, is_bare: false }, None)));
            }
        }
        self.check_space(dir, made.size())?;
        let copy = temp_in(dir)?.into_temp_path();
        let picture = picture::copy(&self.media, &self.storage, &self.derived, asset, &copy).at(&copy)?;
        Ok(picture.map(|picture| (picture, Some(copy))))
    }

    /// Refuses to write `size` bytes to `path` that the server needs.
    fn check_space(&self, path: &Path, size: u64) -> Result<(), ExportError> {
        if self.space.fits_beside(&self.target, size) {
            return Ok(());
        }
        Err(ExportError::Io { path: path.to_owned(), error: io::ErrorKind::StorageFull.into() })
    }

    /// Lists a directory of the target once, removing what an interrupted export left unfinished.
    fn list(&mut self, dir_name: &str) -> Result<(), ExportError> {
        let dir = self.dirs.entry(dir_name.to_owned()).or_default();
        if dir.listed {
            return Ok(());
        }
        let path = self.target.join(dir_name);
        for entry in std::fs::read_dir(&path).at(&path)? {
            let entry = entry.at(&path)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(TEMP_PREFIX) {
                files::remove(&entry).at(&entry.path())?;
            } else {
                dir.on_disk.insert(name.to_lowercase(), name);
            }
        }
        dir.listed = true;
        Ok(())
    }

    /// Whether the asset's originals and its sidecar can have their names in the directory.
    fn is_free(&self, dir_name: &str, asset: &Asset, placed: &Placed) -> Result<bool, ExportError> {
        let dir = &self.dirs[dir_name];
        let taken = |name: &str| dir.reserved.get(&name.to_lowercase()).is_some_and(|owner| *owner != asset.id);
        for (resource, name) in asset.resources.iter().zip(&placed.files) {
            if taken(name) {
                return Ok(false);
            }
            if let Some(on_disk) = dir.on_disk.get(&name.to_lowercase()) {
                let path = self.target.join(dir_name).join(on_disk);
                if on_disk != name || !holds(&path, resource.sha256, resource.size).at(&path)? {
                    return Ok(false);
                }
            }
        }
        if taken(&placed.sidecar) {
            return Ok(false);
        }
        Ok(match dir.on_disk.get(&placed.sidecar.to_lowercase()) {
            Some(on_disk) => {
                on_disk == &placed.sidecar && is_sidecar_of(&self.target.join(dir_name).join(on_disk), asset.id)
            }
            None => true,
        })
    }

    /// Whether the `picture`, if any, can have its name in the directory: nobody else has it, and a file there is
    /// that picture or `earlier`, which the last export put there and nobody changed since.
    fn picture_fits(
        &self,
        dir_name: &str,
        asset: &Asset,
        placed: &Placed,
        picture: Option<&Picture>,
        earlier: Option<&Written>,
    ) -> Result<bool, ExportError> {
        let (Some(name), Some(picture)) = (&placed.picture, picture) else { return Ok(true) };
        let (dir, key) = (&self.dirs[dir_name], name.to_lowercase());
        if dir.reserved.get(&key).is_some_and(|owner| *owner != asset.id)
            || placed.files.iter().any(|file| file.to_lowercase() == key)
        {
            return Ok(false);
        }
        let Some(on_disk) = dir.on_disk.get(&key) else { return Ok(true) };
        let path = self.target.join(dir_name).join(on_disk);
        if on_disk != name {
            return Ok(false);
        }
        if let Some(earlier) = earlier.filter(|earlier| earlier.name == *name) {
            let is_same = earlier.sha256 == picture.sha256.to_string();
            if (is_same && size_of(&path).at(&path)? == Some(earlier.size)) || earlier.is_at(&path).at(&path)? {
                return Ok(true);
            }
        }
        holds(&path, picture.sha256, picture.size).at(&path)
    }

    /// Puts a resource's file in place: kept, moved from where the last export put it, linked or copied. `false` when
    /// its original cannot be found.
    fn put(
        &mut self,
        dir_name: &str,
        resource: &Resource,
        name: &str,
        earlier: Option<(&Entry, &Written)>,
    ) -> Result<bool, ExportError> {
        if self.is_in_place(dir_name, name, resource.sha256, resource.size, earlier)? {
            return Ok(true);
        }
        let path = self.target.join(dir_name).join(name);
        let original = self.storage.original_path(resource.sha256);
        if !original.is_file() {
            return Ok(false);
        }
        if self.link && !self.summary.copied_instead_of_linked {
            let linked = make_read_only(&original).and_then(|()| std::fs::hard_link(&original, &path));
            match linked {
                Ok(()) => {
                    self.record(dir_name, name);
                    self.summary.linked += 1;
                    return Ok(true);
                }
                // A copy fails for the same reason when it is not one of these.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::CrossesDevices | io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported
                    ) =>
                {
                    self.summary.copied_instead_of_linked = true;
                }
                Err(error) => return Err(ExportError::Io { path, error }),
            }
        }
        self.check_space(&path, resource.size)?;
        let mut temp = temp_in(&self.target.join(dir_name))?;
        let mut source = File::open(&original).at(&original)?;
        io::copy(&mut source, temp.as_file_mut()).at(&path)?;
        temp.persist_noclobber(&path).map_err(|error| ExportError::Io { path: path.clone(), error: error.error })?;
        self.record(dir_name, name);
        self.summary.copied += 1;
        Ok(true)
    }

    /// Whether the file is in place already, moved from where the last export put it if need be.
    fn is_in_place(
        &mut self,
        dir_name: &str,
        name: &str,
        sha256: Sha256,
        size: u64,
        earlier: Option<(&Entry, &Written)>,
    ) -> Result<bool, ExportError> {
        let path = self.target.join(dir_name).join(name);
        if let Some((entry, written)) = earlier
            && written.sha256 == sha256.to_string()
        {
            let old = self.target.join(&entry.dir).join(&written.name);
            if size_of(&old).at(&old)? == Some(written.size) {
                if old == path {
                    self.summary.unchanged += 1;
                    return Ok(true);
                }
                if !path.exists() {
                    std::fs::rename(&old, &path).at(&path)?;
                    self.record(dir_name, name);
                    self.summary.moved += 1;
                    return Ok(true);
                }
            }
        }
        if holds(&path, sha256, size).at(&path)? {
            self.summary.unchanged += 1;
            return Ok(true);
        }
        Ok(false)
    }

    /// Puts the picture of an edit in place, whose new `copy` replaces the one of the last export.
    fn put_picture(
        &mut self,
        dir_name: &str,
        name: &str,
        picture: &Picture,
        copy: Option<TempPath>,
        earlier: Option<(&Entry, &Written)>,
    ) -> Result<(), ExportError> {
        if self.is_in_place(dir_name, name, picture.sha256, picture.size, earlier)? {
            return Ok(());
        }
        let path = self.target.join(dir_name).join(name);
        let Some(copy) = copy else { return Err(io::Error::from(io::ErrorKind::AlreadyExists)).at(&path) };
        let replaces = earlier.is_some_and(|(entry, written)| entry.dir == dir_name && written.name == name);
        let placed = if replaces { copy.persist(&path) } else { copy.persist_noclobber(&path) };
        placed.map_err(|error| ExportError::Io { path: path.clone(), error: error.error })?;
        self.record(dir_name, name);
        self.summary.copied += 1;
        Ok(())
    }

    /// Removes the picture the last export wrote, unless somebody changed it since.
    fn remove_picture(&mut self, entry: &Entry, written: &Written) -> Result<(), ExportError> {
        let path = self.target.join(&entry.dir).join(&written.name);
        if written.is_at(&path).at(&path)? {
            std::fs::remove_file(&path).at(&path)?;
            self.dirs.entry(entry.dir.clone()).or_default().on_disk.remove(&written.name.to_lowercase());
        }
        Ok(())
    }

    /// Writes the asset's sidecar unless it holds the same text already; moves the last export's sidecar first.
    fn put_sidecar(
        &mut self,
        dir_name: &str,
        placed: &Placed,
        asset: &Asset,
        picture: Option<&Picture>,
        earlier: Option<PathBuf>,
    ) -> Result<(), ExportError> {
        let path = self.target.join(dir_name).join(&placed.sidecar);
        if let Some(earlier) = earlier
            && earlier != path
            && earlier.is_file()
            && !path.exists()
        {
            std::fs::rename(&earlier, &path).at(&path)?;
            self.record(dir_name, &placed.sidecar);
        }
        let text = sidecar(asset, placed, picture).at(&path)?.into_bytes();
        match std::fs::read(&path) {
            Ok(existing) if existing == text => return Ok(()),
            Ok(_) | Err(_) => {}
        }
        let dir = self.target.join(dir_name);
        let mut temp = temp_in(&dir)?;
        io::Write::write_all(temp.as_file_mut(), &text).at(&path)?;
        temp.persist(&path).map_err(|error| ExportError::Io { path: path.clone(), error: error.error })?;
        self.record(dir_name, &placed.sidecar);
        Ok(())
    }

    fn table_path(&self, sha256: &str) -> PathBuf {
        self.target.join(LOOKS).join(format!("{sha256}.cube"))
    }

    fn has_table(&self, sha256: &str) -> bool {
        self.table_path(sha256).exists()
    }

    fn write_table(&self, sha256: &str, cube: &Cube) -> Result<(), ExportError> {
        self.put_beside(&self.table_path(sha256), cube.to_text(sha256).as_bytes())
    }

    /// Writes a file that is named by a hash, unless it is there.
    fn put_beside(&self, path: &Path, content: &[u8]) -> Result<(), ExportError> {
        if path.exists() {
            return Ok(());
        }
        let dir = path.parent().unwrap_or(&self.target);
        std::fs::create_dir_all(dir).at(dir)?;
        self.check_space(path, content.len() as u64)?;
        let mut temp = temp_in(dir)?;
        io::Write::write_all(temp.as_file_mut(), content).at(path)?;
        temp.persist_noclobber(path).map_err(|error| ExportError::Io { path: path.to_owned(), error: error.error })?;
        Ok(())
    }

    fn record(&mut self, dir_name: &str, name: &str) {
        self.dirs.entry(dir_name.to_owned()).or_default().on_disk.insert(name.to_lowercase(), name.to_owned());
    }

    /// Saves the manifest and counts the assets of earlier exports that were not exported this time.
    fn finish(mut self) -> Result<Summary, ExportError> {
        let path = self.target.join(MANIFEST);
        let text = serde_json::to_vec(&self.manifest)
            .map_err(|error| ExportError::Io { path: path.clone(), error: error.into() })?;
        let mut temp = temp_in(&self.target)?;
        io::Write::write_all(temp.as_file_mut(), &text).at(&path)?;
        temp.as_file().sync_all().at(&path)?;
        temp.persist(&path).map_err(|error| ExportError::Io { path: path.clone(), error: error.error })?;
        self.summary.left = self.manifest.assets.keys().filter(|asset| !self.seen.contains(asset)).count();
        Ok(self.summary)
    }
}

/// The names of an asset's files, the picture of its edit or part of its video, and its sidecar in one directory.
struct Placed {
    files: Vec<String>,
    picture: Option<String>,
    sidecar: String,
}

impl Placed {
    fn all(&self) -> impl Iterator<Item = &String> {
        self.files.iter().chain(&self.picture).chain([&self.sidecar])
    }
}

/// The first names for the files of an asset that are free, all with the same number when they need one.
fn place<E>(
    asset: &Asset,
    picture: Option<&Picture>,
    is_free: impl Fn(&Placed) -> Result<bool, E>,
) -> Result<Placed, E> {
    let names = file_names(asset);
    let mut n = 1;
    loop {
        let files: Vec<_> = names.iter().map(|name| name.numbered(n)).collect();
        let placed = Placed { sidecar: sidecar_name(&files[0]), picture: made(asset, &files[0], picture), files };
        if is_free(&placed)? {
            return Ok(placed);
        }
        n += 1;
    }
}

/// The name of `picture` beside the original `file`.
fn made(asset: &Asset, file: &str, picture: Option<&Picture>) -> Option<String> {
    picture.and(asset.made()).map(|made| made.name(file))
}

fn sidecar_name(file: &str) -> String {
    format!("{file}.json")
}

/// A manifest's directories and names must be ones the export writes, since they become paths.
fn check(manifest: &Manifest) -> Result<(), ExportError> {
    if manifest.version != MANIFEST_VERSION {
        return Err(ExportError::Manifest(format!("unknown version {}", manifest.version)));
    }
    for entry in manifest.assets.values() {
        let dir_ok = entry.dir == UNDATED
            || entry.dir.split_once('/').is_some_and(|(year, month)| {
                year.len() == 4 && month.len() == 2 && year.bytes().chain(month.bytes()).all(|b| b.is_ascii_digit())
            });
        let names_ok = entry.names().all(|name| names::is_safe(name));
        if !dir_ok || !names_ok {
            return Err(ExportError::Manifest(format!("an entry points outside the export: {}", entry.dir)));
        }
    }
    Ok(())
}

/// The directory of an asset: the year and month of its local capture time.
fn month(capture: Option<&Capture>) -> String {
    match capture {
        Some(capture) if (1..=9999).contains(&capture.local.year()) => {
            format!("{:04}/{:02}", capture.local.year(), capture.local.month())
        }
        _ => UNDATED.to_owned(),
    }
}

/// The names of an asset's files, distinct within the asset: each original name, or the primary's stem with an
/// extension from the media type; a second file of the same name, or one that is called like the sidecar, the picture
/// of an edit or the part of a video, gets its role after the stem.
fn file_names(asset: &Asset) -> Vec<Name> {
    let primary = asset.resources.first();
    let fallback_stem =
        primary.and_then(|resource| resource.original_filename.as_deref()).and_then(names::sanitize).map_or_else(
            || match &asset.capture {
                Some(capture) => capture.local.strftime("%Y%m%d_%H%M%S").to_string(),
                None => asset.id.simple().to_string(),
            },
            |name| name.stem,
        );
    let mut taken = HashSet::new();
    let mut names = Vec::new();
    for resource in &asset.resources {
        let name = resource.original_filename.as_deref().and_then(names::sanitize).unwrap_or_else(|| Name {
            stem: fallback_stem.clone(),
            extension: Some(names::extension_for(resource.mime_type.as_deref())),
        });
        let mut candidate = name.clone();
        let mut n = 1;
        while !taken.insert(candidate.numbered(1).to_lowercase()) {
            n += 1;
            let role = db::resources::role_name(resource.role);
            let tag = if n == 2 { role.to_owned() } else { format!("{role}-{n}") };
            candidate = name.tagged(&tag);
        }
        if names.is_empty() {
            let first = candidate.numbered(1);
            taken.extend([names::edited(&first).to_lowercase(), sidecar_name(&first).to_lowercase()]);
            taken.extend([CopyFormat::Mp4, CopyFormat::QuickTime].map(|to| names::trimmed(&first, to).to_lowercase()));
        }
        names.push(candidate);
    }
    names
}

/// Keeps an original from being changed through a link to it. Some shares take the call and keep the file as it is.
fn make_read_only(original: &Path) -> io::Result<()> {
    std::fs::set_permissions(original, Permissions::from_mode(0o444))?;
    let is_writable = std::fs::metadata(original)?.permissions().mode() & 0o222 != 0;
    if is_writable { Err(io::ErrorKind::Unsupported.into()) } else { Ok(()) }
}

/// Whether `path` is a file with exactly these bytes.
fn holds(path: &Path, sha256: Sha256, size: u64) -> io::Result<bool> {
    Ok(size_of(path)? == Some(size) && Storage::hash_file(path)? == sha256)
}

/// The size of the file at `path`; `None` when there is no file.
fn size_of(path: &Path) -> io::Result<Option<u64>> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata.len())),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_sidecar_of(path: &Path, asset: Uuid) -> bool {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|value| value["assetId"] == asset.to_string())
}

fn temp_in(dir: &Path) -> Result<tempfile::NamedTempFile, ExportError> {
    tempfile::Builder::new().prefix(TEMP_PREFIX).tempfile_in(dir).at(dir)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the asset")]
struct Sidecar<'a> {
    asset_id: Uuid,
    kind: &'a str,
    capture: Option<SidecarCapture<'a>>,
    caption: Option<&'a str>,
    favourite: bool,
    /// 1 to 5 stars.
    rating: Option<u8>,
    keywords: &'a [String],
    archived: bool,
    albums: &'a [String],
    location: Option<&'a Coordinates>,
    camera: Option<&'a Camera>,
    #[serde(skip_serializing_if = "Option::is_none")]
    edit: Option<&'a PhotoEdit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    edited_picture: Option<SidecarPicture>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    edit_history: &'a [EditHistoryEntry],
    /// The part of the video that the library shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    trim: Option<VideoTrim>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trimmed_video: Option<SidecarPicture>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    trim_history: &'a [TrimHistoryEntry],
    /// Whether a user corrected what the file says about the time and the place.
    capture_corrected: bool,
    location_corrected: bool,
    people: &'a [String],
    contributor: Contributor<'a>,
    resources: Vec<SidecarResource<'a>>,
}

/// The photo or video as the library shows it.
#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
enum SidecarPicture {
    #[serde(rename_all = "camelCase")]
    Ready {
        file: String,
        size: u64,
        sha256: String,
        /// The file itself says nothing of time, place and camera, since they could not be written into it.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        metadata_failed: bool,
    },
    /// The server has yet to make it, so the export has none.
    Pending,
    /// It could not be made, so the export has none.
    Failed,
}

#[derive(Debug, Serialize)]
struct SidecarCapture<'a> {
    /// The wall-clock time where it was taken.
    local: String,
    /// The UTC offset, when known.
    offset: Option<String>,
    source: &'a str,
}

#[derive(Debug, Serialize)]
struct Contributor<'a> {
    username: &'a str,
    name: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SidecarResource<'a> {
    file: &'a str,
    role: ResourceRole,
    original_filename: Option<&'a str>,
    mime_type: Option<&'a str>,
    size: u64,
    sha256: String,
}

/// A UTC offset as `+hh:mm`.
fn offset_text(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let minutes = seconds.unsigned_abs() / 60;
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The text of the sidecar of `asset`, whose files have the names `placed`.
fn sidecar(asset: &Asset, placed: &Placed, picture: Option<&Picture>) -> io::Result<String> {
    let shown = |state: EditState| match (&placed.picture, picture) {
        (Some(file), Some(picture)) => SidecarPicture::Ready {
            file: file.clone(),
            size: picture.size,
            sha256: picture.sha256.to_string(),
            metadata_failed: picture.is_bare,
        },
        _ if state == EditState::Failed => SidecarPicture::Failed,
        _ => SidecarPicture::Pending,
    };
    let sidecar = Sidecar {
        asset_id: asset.id,
        kind: &asset.kind,
        capture: asset.capture.as_ref().map(|capture| SidecarCapture {
            local: capture.local.to_string(),
            offset: capture.offset.map(offset_text),
            source: &capture.source,
        }),
        caption: asset.caption.as_deref(),
        favourite: asset.favourite,
        rating: asset.rating,
        keywords: &asset.keywords,
        archived: asset.archived,
        albums: &asset.albums,
        location: asset.location.as_ref(),
        camera: asset.camera.as_ref(),
        edit: asset.edit.as_ref().map(|edit| &edit.settings),
        edited_picture: asset.edit.as_ref().map(|edit| shown(edit.state)),
        edit_history: &asset.history,
        trim: asset.trim.as_ref().map(|trim| trim.shown),
        trimmed_video: asset.trim.as_ref().map(|trim| shown(trim.state)),
        trim_history: &asset.trims,
        capture_corrected: asset.capture_corrected,
        location_corrected: asset.location_corrected,
        people: &asset.people,
        contributor: Contributor { username: &asset.contributor_username, name: &asset.contributor_name },
        resources: asset
            .resources
            .iter()
            .zip(&placed.files)
            .map(|(resource, file)| SidecarResource {
                file,
                role: resource.role,
                original_filename: resource.original_filename.as_deref(),
                mime_type: resource.mime_type.as_deref(),
                size: resource.size,
                sha256: resource.sha256.to_string(),
            })
            .collect(),
    };
    Ok(serde_json::to_string_pretty(&sidecar)? + "\n")
}
