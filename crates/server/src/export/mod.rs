//! A readable copy of one library: `<target>/<YYYY>/<MM>/` by local capture time (`undated/` without one), each
//! asset's files under their original names next to each other, and a JSON sidecar per asset (`<file>.json`).
//!
//! The export never overwrites or deletes a file it did not write. A manifest, `.elea-export.json` in the target,
//! records what it wrote, so a rerun copies only what is new, keeps every name it gave and moves the files of an asset
//! whose capture month changed. Without the manifest, a file already in place with the same bytes is taken over
//! instead of copied again. The tables of imported looks that edits use are in `looks/`, named by the hash the sidecars
//! give. Files of assets that left the library or went to the trash stay where they are.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs::{File, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use elea_color::Cube;
use elea_protocol::{Camera, Coordinates, EditHistoryEntry, PhotoEdit, ResourceRole};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::Offset;
use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db;
use crate::space::Space;
use crate::storage::{Sha256, Storage};
use crate::store::{self, Store};

pub(crate) mod names;
pub(crate) mod parts;
#[cfg(test)]
mod tests;

use names::Name;

const MANIFEST: &str = ".elea-export.json";
const MANIFEST_VERSION: u32 = 1;
const UNDATED: &str = "undated";
const LOOKS: &str = "looks";
const TEMP_PREFIX: &str = ".elea-export-";
const TEMP_SUFFIX: &str = ".tmp";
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
    /// Hard links were asked for, but the target is on another file system, so the files were copied.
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
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLibrary(library) => write!(f, "there is no library {library}"),
            Self::OtherLibrary => f.write_str("the target holds the export of another library"),
            Self::Manifest(reason) => write!(f, "the export's {MANIFEST} cannot be read: {reason}"),
            Self::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ExportError {}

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

/// Exports `library` into `target`, with hard links to the originals when `link` is set and the target is on the
/// data directory's file system. On that file system copies stop before they take the space `space` keeps for the
/// server. Reads the database page by page, so it works beside a running server.
pub async fn export(
    store: &Store,
    data_dir: &Path,
    library: Library,
    target: &Path,
    link: bool,
    space: Space,
) -> Result<Summary, ExportError> {
    let (library_id, owner) = store
        .read({
            let library = library.clone();
            move |conn| Ok::<_, ExportError>(library_id(conn, &library)?)
        })
        .await?
        .ok_or(ExportError::UnknownLibrary(library))?;
    let (target, storage) = (target.to_owned(), Storage::at(data_dir));
    let mut writer = blocking(move || Writer::open(target, storage, library_id, link, space)).await??;
    let assets = store.read(move |conn| Ok::<_, ExportError>(assets(conn, library_id)?)).await?;
    for ids in assets.chunks(PAGE) {
        let ids = ids.to_vec();
        let page = store.read(move |conn| Ok::<_, ExportError>(page(conn, library_id, owner, &ids)?)).await?;
        let tables = tables_of(&page);
        let (returned, mut written) = blocking(move || {
            let written = page.iter().try_for_each(|asset| writer.write(asset));
            (writer, written)
        })
        .await?;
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

/// The library's id, and for a personal library its owner, whose albums the sidecars list. Albums are private to
/// their user, so an export of the shared library lists none.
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
    archived: bool,
    contributor_username: String,
    contributor_name: String,
    camera: Option<Camera>,
    location: Option<Coordinates>,
    /// The files are the originals; this is how the library shows them.
    edit: Option<PhotoEdit>,
    history: Vec<EditHistoryEntry>,
    /// The hashes of the tables that looks in the history use.
    tables: Vec<String>,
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

/// The visible assets of the library without those in the trash, in the order they were taken.
fn assets(conn: &Connection, library: Uuid) -> rusqlite::Result<Vec<Uuid>> {
    conn.prepare(
        "SELECT id FROM assets WHERE library_id = ?1 AND trashed_at IS NULL AND primary_resource_id IS NOT NULL \
         ORDER BY captured_local IS NULL, captured_local, captured_nanos, id",
    )?
    .query_map([library.to_string()], |row| db::uuid(row, 0))?
    .collect()
}

/// Those of `assets` that are still in the library and not in the trash, with the albums of `album_owner` they are
/// in.
fn page(conn: &Connection, library: Uuid, album_owner: Option<Uuid>, assets: &[Uuid]) -> rusqlite::Result<Vec<Asset>> {
    let mut statement = conn.prepare(
        "SELECT a.id, a.kind, a.captured_local, a.captured_nanos, a.captured_offset, a.capture_source, a.caption, \
           a.favourite, a.archived, u.username, u.name, p.metadata, p.id, a.latitude, a.longitude, a.altitude, \
           a.location_fixed, a.capture_fixed \
         FROM assets a JOIN users u ON u.id = a.contributor_id JOIN resources p ON p.id = a.primary_resource_id \
         WHERE a.library_id = ?1 AND a.trashed_at IS NULL AND a.id = ?2",
    )?;
    let mut read = |id: &Uuid| {
        let row = statement.query_row((library.to_string(), id.to_string()), |row| Ok((asset(row)?, row.get(12)?)));
        row.optional()
    };
    let rows =
        assets.iter().filter_map(|id| read(id).transpose()).collect::<rusqlite::Result<Vec<(Asset, String)>>>()?;
    let mut resources = conn.prepare(
        "SELECT r.id, r.role, r.blob_sha256, b.size, r.original_filename, r.mime_type \
         FROM resources r JOIN blobs b ON b.sha256 = r.blob_sha256 WHERE r.asset_id = ?1 \
         ORDER BY r.id = ?2 DESC, r.id",
    )?;
    let mut albums = conn.prepare(
        "SELECT al.name FROM album_assets aa JOIN albums al ON al.id = aa.album_id \
         WHERE aa.asset_id = ?1 AND al.user_id = ?2 ORDER BY al.name, al.id",
    )?;
    let mut people = conn.prepare(
        "SELECT DISTINCT p.name FROM faces f JOIN people p ON p.id = f.person_id \
         WHERE f.asset_id = ?1 AND p.name IS NOT NULL ORDER BY p.name",
    )?;
    let mut found = Vec::with_capacity(rows.len());
    for (mut asset, primary) in rows {
        asset.edit = db::edits::settings(conn, asset.id)?;
        asset.history = db::edits::history::of_asset(conn, asset.id)?.entries;
        asset.tables = db::luts::of_asset(conn, asset.id)?;
        if let Some(owner) = album_owner {
            asset.albums = albums
                .query_map((asset.id.to_string(), owner.to_string()), |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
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

/// The asset of a row of [`page`], without its edit, albums, people and files.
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
    Ok(Asset {
        id: db::uuid(row, 0)?,
        kind: row.get(1)?,
        capture,
        caption: row.get(6)?,
        favourite: row.get(7)?,
        archived: row.get(8)?,
        contributor_username: row.get(9)?,
        contributor_name: row.get(10)?,
        camera,
        location: db::assets::location_of(row, 13, in_file)?,
        edit: None,
        history: Vec::new(),
        tables: Vec::new(),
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Written {
    name: String,
    sha256: String,
    size: u64,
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
    link: bool,
    space: Space,
    manifest: Manifest,
    dirs: HashMap<String, Dir>,
    seen: HashSet<Uuid>,
    summary: Summary,
}

impl Writer {
    fn open(target: PathBuf, storage: Storage, library: Uuid, link: bool, space: Space) -> Result<Self, ExportError> {
        std::fs::create_dir_all(&target).at(&target)?;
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
            for name in entry.files.values().map(|written| &written.name).chain([&entry.sidecar]) {
                dir.reserved.insert(name.to_lowercase(), *asset);
            }
        }
        Ok(Self { target, storage, link, space, manifest, dirs, seen: HashSet::new(), summary: Summary::default() })
    }

    fn write(&mut self, asset: &Asset) -> Result<(), ExportError> {
        self.seen.insert(asset.id);
        self.summary.assets += 1;
        let dir_name = month(asset.capture.as_ref());
        let dir_path = self.target.join(&dir_name);
        std::fs::create_dir_all(&dir_path).at(&dir_path)?;
        self.list(&dir_name)?;
        let previous = self.manifest.assets.get(&asset.id).cloned();
        let names = match &previous {
            Some(entry) if entry.dir == dir_name && asset.resources.iter().all(|r| entry.files.contains_key(&r.id)) => {
                Placed {
                    files: asset.resources.iter().map(|r| entry.files[&r.id].name.clone()).collect(),
                    sidecar: entry.sidecar.clone(),
                }
            }
            _ => self.place(&dir_name, asset)?,
        };

        let mut files = BTreeMap::new();
        for (resource, name) in asset.resources.iter().zip(&names.files) {
            let earlier = previous.as_ref().and_then(|entry| Some((entry, entry.files.get(&resource.id)?)));
            if self.put(&dir_name, resource, name, earlier)? {
                let written = Written { name: name.clone(), sha256: resource.sha256.to_string(), size: resource.size };
                files.insert(resource.id, written);
            } else {
                self.summary.missing.push((asset.id, resource.sha256));
            }
        }
        let earlier_sidecar = previous.as_ref().map(|entry| self.target.join(&entry.dir).join(&entry.sidecar));
        self.put_sidecar(&dir_name, &names, asset, earlier_sidecar)?;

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
        self.manifest.assets.insert(asset.id, Entry { dir: dir_name, sidecar: names.sidecar, files });
        Ok(())
    }

    /// Lists a directory of the target once, removing temporary files an interrupted export left.
    fn list(&mut self, dir_name: &str) -> Result<(), ExportError> {
        let dir = self.dirs.entry(dir_name.to_owned()).or_default();
        if dir.listed {
            return Ok(());
        }
        let path = self.target.join(dir_name);
        for entry in std::fs::read_dir(&path).at(&path)? {
            let entry = entry.at(&path)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX) {
                std::fs::remove_file(entry.path()).at(&entry.path())?;
            } else {
                dir.on_disk.insert(name.to_lowercase(), name);
            }
        }
        dir.listed = true;
        Ok(())
    }

    /// Picks names for all files of an asset that are free in the directory, numbering them together when needed.
    fn place(&self, dir_name: &str, asset: &Asset) -> Result<Placed, ExportError> {
        let names = file_names(asset);
        let dir = &self.dirs[dir_name];
        for n in 1.. {
            let placed = Placed::numbered(&names, n);
            if self.is_free(dir_name, dir, asset, &placed)? {
                return Ok(placed);
            }
        }
        unreachable!("some number is always free")
    }

    fn is_free(&self, dir_name: &str, dir: &Dir, asset: &Asset, placed: &Placed) -> Result<bool, ExportError> {
        let taken = |name: &str| dir.reserved.get(&name.to_lowercase()).is_some_and(|owner| *owner != asset.id);
        for (resource, name) in asset.resources.iter().zip(&placed.files) {
            if taken(name) {
                return Ok(false);
            }
            if let Some(on_disk) = dir.on_disk.get(&name.to_lowercase()) {
                let path = self.target.join(dir_name).join(on_disk);
                if on_disk != name || !holds(&path, resource).at(&path)? {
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

    /// Puts a resource's file in place: kept, moved from where the last export put it, linked or copied. `false` when
    /// its original cannot be found.
    fn put(
        &mut self,
        dir_name: &str,
        resource: &Resource,
        name: &str,
        earlier: Option<(&Entry, &Written)>,
    ) -> Result<bool, ExportError> {
        let path = self.target.join(dir_name).join(name);
        if let Some((entry, written)) = earlier {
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
        if holds(&path, resource).at(&path)? {
            self.summary.unchanged += 1;
            return Ok(true);
        }
        let original = self.storage.original_path(resource.sha256);
        if !original.is_file() {
            return Ok(false);
        }
        let dir = self.target.join(dir_name);
        if self.link && !self.summary.copied_instead_of_linked {
            std::fs::set_permissions(&original, Permissions::from_mode(0o444)).at(&original)?;
            match std::fs::hard_link(&original, &path) {
                Ok(()) => {
                    self.record(dir_name, name);
                    self.summary.linked += 1;
                    return Ok(true);
                }
                Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                    self.summary.copied_instead_of_linked = true;
                }
                Err(error) => return Err(ExportError::Io { path, error }),
            }
        }
        if !self.space.fits_beside(&self.target, resource.size) {
            return Err(ExportError::Io { path, error: io::ErrorKind::StorageFull.into() });
        }
        let mut temp = temp_in(&dir)?;
        let mut source = File::open(&original).at(&original)?;
        io::copy(&mut source, temp.as_file_mut()).at(&path)?;
        temp.persist_noclobber(&path).map_err(|error| ExportError::Io { path: path.clone(), error: error.error })?;
        self.record(dir_name, name);
        self.summary.copied += 1;
        Ok(true)
    }

    /// Writes the asset's sidecar unless it holds the same text already; moves the last export's sidecar first.
    fn put_sidecar(
        &mut self,
        dir_name: &str,
        placed: &Placed,
        asset: &Asset,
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
        let text = sidecar(asset, &placed.files).at(&path)?.into_bytes();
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
        let (dir, path) = (self.target.join(LOOKS), self.table_path(sha256));
        std::fs::create_dir_all(&dir).at(&dir)?;
        let text = cube.to_text(sha256);
        if !self.space.fits_beside(&self.target, text.len() as u64) {
            return Err(ExportError::Io { path, error: io::ErrorKind::StorageFull.into() });
        }
        let mut temp = temp_in(&dir)?;
        io::Write::write_all(temp.as_file_mut(), text.as_bytes()).at(&path)?;
        temp.persist_noclobber(&path).map_err(|error| ExportError::Io { path, error: error.error })?;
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

/// The names of an asset's files and its sidecar in one directory.
struct Placed {
    files: Vec<String>,
    sidecar: String,
}

impl Placed {
    /// `names`, with the number `n` when it is above 1.
    fn numbered(names: &[Name], n: u32) -> Self {
        Self {
            files: names.iter().map(|name| name.numbered(n)).collect(),
            sidecar: format!("{}.json", names[0].numbered(n)),
        }
    }

    fn all(&self) -> impl Iterator<Item = &String> {
        self.files.iter().chain([&self.sidecar])
    }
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
        let names_ok = entry
            .files
            .values()
            .map(|written| written.name.as_str())
            .chain([entry.sidecar.as_str()])
            .all(names::is_safe);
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
/// extension from the media type; a second file of the same name gets its role after the stem.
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
        names.push(candidate);
    }
    names
}

/// Whether `path` is a file with exactly the resource's bytes.
fn holds(path: &Path, resource: &Resource) -> io::Result<bool> {
    if size_of(path)? != Some(resource.size) {
        return Ok(false);
    }
    Ok(Storage::hash_file(path)? == resource.sha256)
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
    tempfile::Builder::new().prefix(TEMP_PREFIX).suffix(TEMP_SUFFIX).tempfile_in(dir).at(dir)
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
    archived: bool,
    albums: &'a [String],
    location: Option<&'a Coordinates>,
    camera: Option<&'a Camera>,
    #[serde(skip_serializing_if = "Option::is_none")]
    edit: Option<&'a PhotoEdit>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    edit_history: &'a [EditHistoryEntry],
    /// Whether a user corrected what the file says about the time and the place.
    capture_corrected: bool,
    location_corrected: bool,
    people: &'a [String],
    contributor: Contributor<'a>,
    resources: Vec<SidecarResource<'a>>,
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

/// The text of the sidecar of `asset`, whose files are called `files`.
fn sidecar(asset: &Asset, files: &[String]) -> io::Result<String> {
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
        archived: asset.archived,
        albums: &asset.albums,
        location: asset.location.as_ref(),
        camera: asset.camera.as_ref(),
        edit: asset.edit.as_ref(),
        edit_history: &asset.history,
        capture_corrected: asset.capture_corrected,
        location_corrected: asset.location_corrected,
        people: &asset.people,
        contributor: Contributor { username: &asset.contributor_username, name: &asset.contributor_name },
        resources: asset
            .resources
            .iter()
            .zip(files)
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
