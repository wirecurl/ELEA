//! Exports a user downloads: everything of one library in ZIP archives of a chosen size.
//!
//! Preparing an export writes down which files each part holds and what is known about their photos, below
//! `exports/<id>/` in the derived directory. The parts themselves are never stored: each is put together from the
//! originals while it is downloaded, always the same way, so a download that broke off goes on where it stopped.
//!
//! An export is a picture of the library at the time it was prepared. What arrived later is not in it; what its user
//! no longer sees, or what is gone from the disk, is left out of a part that is downloaded afterwards. A photo that is
//! edited, or edited anew, later on stays as it was: the export has copies of the pictures of edits.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use elea_color::Cube;
use elea_protocol::{Export, ExportCreate, ExportPart, ExportState};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use super::picture::{self, Picture};
use super::{Asset, LOOKS, PAGE, SUBJECTS, SubjectMap, month, place, sidecar, size_of, tables_of};
use crate::DISPLAY_NAME;
use crate::db;
use crate::downloads::zip::{self, DosTime, Entry};
use crate::downloads::{Checksums, Contents, File as Member, Source};
use crate::error::Error;
use crate::state::AppState;
use crate::storage::{Sha256, Storage};

/// How long an export can be downloaded.
pub const KEPT_DAYS: i64 = 30;
/// The smallest and largest size of a part in bytes.
pub const PART_SIZES: std::ops::RangeInclusive<u64> = 100_000_000..=100_000_000_000;

const SUMMARY: &str = "export.json";
const TEMP_PREFIX: &str = ".preparing-";
/// The directory in an export with the pictures of edits, by asset.
const PICTURES: &str = "pictures";
/// The bytes a file takes in the list of checksums beside its path: the SHA-256, two spaces and the end of the line.
const CHECKSUM_LINE: usize = 64 + 2 + 1;
/// What the server writes down for a photo, and into the picture of its edit, takes less than this, without its
/// history.
const NOTES_PER_ASSET: u64 = 4096;
/// A table of a look takes less than this for each byte it is stored in.
const TEXT_PER_BYTE: u64 = 4;
/// A state in the history of a photo takes less than this.
const NOTES_PER_STATE: u64 = 2048;

/// The exports being prepared, and those that could not be.
#[derive(Debug, Clone, Default)]
pub struct Exports {
    /// By user and library.
    preparing: Arc<Mutex<HashMap<(Uuid, Uuid), Preparing>>>,
    /// Reading a whole library keeps the disk busy, so one export is prepared at a time.
    turn: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Debug, Clone)]
struct Preparing {
    id: Uuid,
    started_at: OffsetDateTime,
    photos: u64,
    includes_hidden: bool,
    error: Option<&'static str>,
}

/// An export that is ready, as it is stored.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Ready {
    id: Uuid,
    user: Uuid,
    library: Uuid,
    /// Whether it holds what the user hides too. Earlier versions wrote nothing about it.
    #[serde(default)]
    includes_hidden: bool,
    /// The folder every file is in, and how the archives are called.
    name: String,
    created_at: i64,
    missing: u64,
    parts: Vec<Part>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Part {
    photos: u64,
    size: u64,
    /// The first and last day its photos were taken, as `YYYY-MM-DD`.
    from: Option<String>,
    to: Option<String>,
}

/// What a part holds.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Plan {
    assets: Vec<Planned>,
    tables: Vec<PlannedTable>,
}

/// The table of an imported look. It is in the first part with a photo that uses it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlannedTable {
    /// The hash the sidecars name it by.
    lut: String,
    /// As a `.cube` file, which is kept with the export.
    file: PlannedFile,
}

/// An asset in a part.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Planned {
    id: Uuid,
    /// Seconds of the local capture time, as if it were UTC.
    captured: Option<i64>,
    files: Vec<PlannedFile>,
    /// The picture of its edit, or the part of a trimmed video.
    picture: Option<PlannedFile>,
    /// The maps of the subjects that its masks are of, which others may have as well. Earlier versions had none.
    #[serde(default)]
    subjects: Vec<PlannedFile>,
    sidecar: PlannedText,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlannedFile {
    path: String,
    sha256: String,
    size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlannedText {
    path: String,
    text: String,
}

impl PlannedTable {
    fn entry(&self, made: i64) -> Entry {
        let PlannedFile { path, size, .. } = &self.file;
        Entry { name: path.clone(), size: *size, modified: DosTime::from_local(Some(made)) }
    }
}

impl Ready {
    fn expires_at(&self) -> i64 {
        self.created_at + KEPT_DAYS * 24 * 60 * 60
    }

    fn describe(&self, dir: &Path) -> Result<Export, Error> {
        let parts = (1u32..).zip(&self.parts);
        Ok(Export {
            id: self.id,
            library_id: self.library,
            state: ExportState::Ready,
            includes_hidden: self.includes_hidden,
            created_at: at(self.created_at)?,
            expires_at: Some(at(self.expires_at())?),
            photos: self.parts.iter().map(|part| part.photos).sum(),
            size: self.parts.iter().map(|part| part.size).sum(),
            missing: self.missing,
            parts: parts
                .map(|(number, part)| ExportPart {
                    number,
                    photos: part.photos,
                    size: part.size,
                    from: part.from.clone(),
                    to: part.to.clone(),
                    downloaded: fetched_mark(dir, number).exists(),
                })
                .collect(),
            error: None,
        })
    }
}

fn at(seconds: i64) -> Result<OffsetDateTime, Error> {
    OffsetDateTime::from_unix_timestamp(seconds).map_err(Error::internal)
}

fn plan_path(dir: &Path, number: u32) -> PathBuf {
    dir.join(format!("part-{number}.json"))
}

fn table_path(dir: &Path, lut: &str) -> PathBuf {
    dir.join(LOOKS).join(format!("{lut}.cube"))
}

fn subject_path(dir: &Path, sha256: &str) -> PathBuf {
    dir.join(SUBJECTS).join(format!("{sha256}.png"))
}

/// Where the picture of an edit or the part of a video is kept, whatever its format.
fn picture_path(dir: &Path, asset: Uuid) -> PathBuf {
    dir.join(PICTURES).join(format!("{asset}.jpg"))
}

fn checksums_path(dir: &Path, number: u32) -> PathBuf {
    dir.join(format!("part-{number}.crc32"))
}

fn fetched_mark(dir: &Path, number: u32) -> PathBuf {
    dir.join(format!("part-{number}.downloaded"))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, Error> + Send + 'static) -> Result<T, Error> {
    tokio::task::spawn_blocking(f).await.map_err(Error::internal)?
}

/// What is told of an export with hidden photos while their area is closed.
fn locked(export: &Export) -> Export {
    let Export { id, library_id, includes_hidden, created_at, .. } = *export;
    Export {
        id,
        library_id,
        state: ExportState::Locked,
        includes_hidden,
        created_at,
        expires_at: None,
        photos: 0,
        size: 0,
        missing: 0,
        parts: Vec::new(),
        error: None,
    }
}

/// The exports of `user`, the newest first, for whom the hidden area may be open.
pub async fn list(state: &AppState, user: Uuid, hidden_open: bool) -> Result<Vec<Export>, Error> {
    let dir = state.derived().exports_dir();
    let preparing: Vec<Export> = {
        let preparing = state.exports().preparing.lock().unwrap_or_else(PoisonError::into_inner);
        let of_user = preparing.iter().filter(|((of, _), _)| *of == user);
        of_user.map(|((_, library), export)| export.describe(*library)).collect()
    };
    let ready = blocking(move || {
        let mut found = Vec::new();
        for (dir, ready) in stored(&dir)? {
            if ready.user == user && ready.expires_at() > db::now() {
                found.push(ready.describe(&dir)?);
            }
        }
        Ok(found)
    })
    .await?;
    let mut exports = [preparing, ready].concat();
    exports.sort_by_key(|export| std::cmp::Reverse(export.created_at));
    let told = |export: Export| if export.includes_hidden && !hidden_open { locked(&export) } else { export };
    Ok(exports.into_iter().map(told).collect())
}

impl Preparing {
    fn describe(&self, library: Uuid) -> Export {
        Export {
            id: self.id,
            library_id: library,
            state: if self.error.is_some() { ExportState::Failed } else { ExportState::Preparing },
            includes_hidden: self.includes_hidden,
            created_at: self.started_at,
            expires_at: None,
            photos: self.photos,
            size: 0,
            missing: 0,
            parts: Vec::new(),
            error: self.error.map(str::to_owned),
        }
    }
}

fn is_temporary(dir: &Path) -> bool {
    dir.file_name().is_some_and(|name| name.to_string_lossy().starts_with(TEMP_PREFIX))
}

/// Every complete export in `root` with its directory. One that cannot be read is skipped.
fn stored(root: &Path) -> Result<Vec<(PathBuf, Ready)>, Error> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::internal(error)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let dir = entry.map_err(Error::internal)?.path();
        if !is_temporary(&dir)
            && let Ok(Some(ready)) = read_json(&dir.join(SUMMARY))
        {
            found.push((dir, ready));
        }
    }
    Ok(found)
}

/// Starts preparing the export `user` orders, who must be a member of the library. It takes the place of an earlier one
/// of that library once it is ready.
pub async fn prepare(state: &AppState, user: Uuid, order: ExportCreate) -> Result<Export, Error> {
    let ExportCreate { library_id: library, include_hidden: includes_hidden, .. } = order;
    let (photos, states, tables, subjects, pictures) = state
        .store()
        .read(move |conn| {
            if !db::libraries::is_member(conn, library, user)? {
                return Err(Error::not_found("library_not_found"));
            }
            // A `usize` always fits in a `u64` on the platforms the server builds for.
            let photos = super::assets(conn, library, left_out(user, includes_hidden))?.len() as u64;
            let states = db::edits::history::states_in(conn, library)? + db::trims::states_in(conn, library)?;
            let (tables, subjects) = (db::luts::size_in(conn, library)?, db::subjects::size_in(conn, library)?);
            Ok((photos, states, tables, subjects, picture::total_size(conn, library)?))
        })
        .await?;
    let needed = [(photos, NOTES_PER_ASSET), (states, NOTES_PER_STATE), (tables, TEXT_PER_BYTE)]
        .into_iter()
        .fold(pictures.saturating_add(subjects), |sum, (count, size)| sum.saturating_add(count.saturating_mul(size)));
    if !state.space().fits_derived(needed).await {
        return Err(Error::InsufficientStorage);
    }
    state.storage().reach().visit().await?;
    let (id, started_at) = (Uuid::now_v7(), OffsetDateTime::now_utc());
    let export = Preparing { id, started_at, photos, includes_hidden, error: None };
    {
        let mut preparing = state.exports().preparing.lock().unwrap_or_else(PoisonError::into_inner);
        if preparing.iter().any(|((of, _), export)| *of == user && export.error.is_none()) {
            return Err(Error::conflict("export_running", "another export is being prepared for the user"));
        }
        preparing.insert((user, library), export.clone());
    }
    let running = state.clone();
    tokio::spawn(async move {
        let written = {
            let _turn = running.exports().turn.lock().await;
            running.storage().reach().using(write(&running, id, user, order)).await
        };
        let mut preparing = running.exports().preparing.lock().unwrap_or_else(PoisonError::into_inner);
        match written {
            Ok(()) => {
                preparing.remove(&(user, library));
            }
            Err(error) => {
                tracing::error!(%error, "an export could not be prepared");
                if let Some(export) = preparing.get_mut(&(user, library)) {
                    export.error = Some(match error {
                        Error::InsufficientStorage => "insufficient_storage",
                        Error::OriginalsAway => "originals_unavailable",
                        _ => "internal",
                    });
                }
            }
        }
    });
    Ok(export.describe(library))
}

/// Whose hidden photos an export of `user` goes without.
fn left_out(user: Uuid, includes_hidden: bool) -> Option<Uuid> {
    (!includes_hidden).then_some(user)
}

async fn write(state: &AppState, id: Uuid, user: Uuid, order: ExportCreate) -> Result<(), Error> {
    let ExportCreate { library_id: library, part_bytes, include_hidden: includes_hidden } = order;
    let visit = state.storage().reach().visit().await?;
    let (assets, name) = state
        .store()
        .read(move |conn| {
            let assets = super::assets(conn, library, left_out(user, includes_hidden))?;
            Ok::<_, Error>((assets, folder(conn, library)?))
        })
        .await?;
    let root = state.derived().exports_dir();
    let mut planner = blocking({
        let (root, state) = (root.clone(), state.clone());
        move || {
            fs::create_dir_all(&root).map_err(Error::internal)?;
            let dir = tempfile::Builder::new().prefix(TEMP_PREFIX).tempdir_in(&root).map_err(Error::internal)?;
            fs::create_dir(dir.path().join(PICTURES)).map_err(Error::internal)?;
            let created_at = db::now();
            let ready = Ready { id, user, library, includes_hidden, name, created_at, missing: 0, parts: Vec::new() };
            Ok(Planner {
                dir,
                state,
                part_bytes,
                ready,
                taken: HashSet::new(),
                tables: HashMap::new(),
                part: Plan::default(),
                current: Part::default(),
            })
        }
    })
    .await?;
    for ids in assets.chunks(PAGE) {
        let ids = ids.to_vec();
        let page =
            state.store().read(move |conn| Ok::<_, Error>(super::page(conn, library, Some(user), &ids)?)).await?;
        for lut in tables_of(&page) {
            if planner.tables.contains_key(&lut) {
                continue;
            }
            let hash = lut.clone();
            let content = state.store().read(move |conn| Ok::<_, Error>(db::luts::find(conn, &hash)?)).await?;
            if let Some(cube) = content.as_deref().and_then(Cube::from_bytes) {
                planner = blocking(move || {
                    planner.keep_table(lut, &cube)?;
                    Ok(planner)
                })
                .await?;
            }
        }
        planner = blocking(move || {
            page.iter().try_for_each(|asset| planner.add(asset))?;
            Ok(planner)
        })
        .await?;
    }
    // Originals nobody could look for are not missing, and an earlier export stays until one takes its place.
    state.storage().reach().still(visit).await?;
    blocking(move || planner.finish(&root)).await
}

/// The folder everything is in, which a member's two exports never share. Usernames are safe in file names.
fn folder(conn: &rusqlite::Connection, library: Uuid) -> rusqlite::Result<String> {
    let owner: Option<String> = conn.query_row(
        "SELECT u.username FROM libraries l LEFT JOIN users u ON u.id = l.owner_id WHERE l.id = ?1",
        [library.to_string()],
        |row| row.get(0),
    )?;
    Ok(owner.map_or_else(
        || format!("{DISPLAY_NAME}-shared-library"),
        |username| format!("{DISPLAY_NAME}-library-of-{username}"),
    ))
}

/// Spreads the assets of an export over its parts.
struct Planner {
    dir: tempfile::TempDir,
    state: AppState,
    part_bytes: u64,
    ready: Ready,
    /// Paths in the export, lower-cased, so that no two differ only in case.
    taken: HashSet<String>,
    /// The tables of looks by their hash; `None` once a part has one.
    tables: HashMap<String, Option<PlannedTable>>,
    part: Plan,
    current: Part,
}

impl Planner {
    /// Writes the table `lut` beside the plan.
    fn keep_table(&mut self, lut: String, cube: &Cube) -> Result<(), Error> {
        let path = table_path(self.dir.path(), &lut);
        let text = cube.to_text(&lut);
        fs::create_dir_all(self.dir.path().join(LOOKS)).map_err(Error::internal)?;
        fs::write(path, &text).map_err(Error::internal)?;
        let file = PlannedFile {
            path: format!("{}/{LOOKS}/{lut}.cube", self.ready.name),
            sha256: Sha256::of(text.as_bytes()).to_string(),
            // A `usize` always fits in a `u64` on the platforms the server builds for.
            size: text.len() as u64,
        };
        self.tables.insert(lut.clone(), Some(PlannedTable { lut, file }));
        Ok(())
    }

    fn add(&mut self, asset: &Asset) -> Result<(), Error> {
        let planned = self.plan(asset)?;
        let tables: Vec<PlannedTable> =
            asset.tables.iter().filter_map(|lut| self.tables.get_mut(lut)?.take()).collect();
        let mut entries: Vec<Entry> = members(self.state.storage(), self.dir.path(), &planned, |_, _| Ok(true))?
            .into_iter()
            .map(|(_, member)| member.entry)
            .collect();
        entries.extend(tables.iter().map(|table| table.entry(self.ready.created_at)));
        let listed: usize = entries.iter().map(|entry| CHECKSUM_LINE + entry.name.len()).sum();
        // A `usize` always fits in a `u64` on the platforms the server builds for.
        let size = zip::length(&entries) - zip::length(&[]) + listed as u64;
        // The files of one asset stay together, so a part grows past its size only for a single large one.
        if !self.part.assets.is_empty() && self.current.size + size > self.part_bytes {
            self.close()?;
        }
        self.current.photos += 1;
        self.current.size += size;
        // The assets come in the order they were taken.
        if let Some(capture) = &asset.capture {
            let day = capture.local.date().to_string();
            self.current.from.get_or_insert_with(|| day.clone());
            self.current.to = Some(day);
        }
        self.part.assets.push(planned);
        self.part.tables.extend(tables);
        Ok(())
    }

    fn plan(&mut self, asset: &Asset) -> Result<Planned, Error> {
        let kept = picture_path(self.dir.path(), asset.id);
        let picture = picture::copy(self.state.media(), self.state.storage(), self.state.derived(), asset, &kept)
            .map_err(Error::internal)?;
        let dir = format!("{}/{}", self.ready.name, month(asset.capture.as_ref()));
        let placed = place(asset, picture.as_ref(), |placed| {
            let is_free = |name: &String| !self.taken.contains(&format!("{dir}/{name}").to_lowercase());
            Ok::<_, Error>(placed.all().all(is_free))
        })?;
        self.taken.extend(placed.all().map(|name| format!("{dir}/{name}").to_lowercase()));
        let mut files = Vec::new();
        for (resource, name) in asset.resources.iter().zip(&placed.files) {
            if self.state.storage().holds(resource.sha256, resource.size).map_err(Error::internal)? {
                let path = format!("{dir}/{name}");
                files.push(PlannedFile { path, sha256: resource.sha256.to_string(), size: resource.size });
            } else {
                self.ready.missing += 1;
            }
        }
        let text = sidecar(asset, &placed, picture.as_ref()).map_err(Error::internal)?;
        let picture = placed.picture.as_ref().zip(picture).map(|(name, Picture { sha256, size, .. })| PlannedFile {
            path: format!("{dir}/{name}"),
            sha256: sha256.to_string(),
            size,
        });
        let subjects = asset.subjects.iter().map(|map| self.keep_subject(map)).collect::<Result<_, _>>()?;
        Ok(Planned {
            id: asset.id,
            captured: asset.capture.as_ref().map(|capture| capture.seconds),
            files,
            picture,
            subjects,
            sidecar: PlannedText { path: format!("{dir}/{}", placed.sidecar), text },
        })
    }

    /// Writes the map of a subject beside the plan.
    fn keep_subject(&self, map: &SubjectMap) -> Result<PlannedFile, Error> {
        fs::create_dir_all(self.dir.path().join(SUBJECTS)).map_err(Error::internal)?;
        fs::write(subject_path(self.dir.path(), &map.sha256), &map.png).map_err(Error::internal)?;
        let path = format!("{}/{}", self.ready.name, map.path());
        // A `usize` always fits in a `u64` on the platforms the server builds for.
        Ok(PlannedFile { path, sha256: map.sha256.clone(), size: map.png.len() as u64 })
    }

    fn close(&mut self) -> Result<(), Error> {
        self.ready.parts.push(std::mem::take(&mut self.current));
        let number = u32::try_from(self.ready.parts.len()).map_err(Error::internal)?;
        write_json(&plan_path(self.dir.path(), number), &std::mem::take(&mut self.part))
    }

    /// Puts the finished export in place of an earlier one.
    fn finish(mut self, root: &Path) -> Result<(), Error> {
        if !self.part.assets.is_empty() {
            self.close()?;
        }
        // The names in an archive say how many there are, which is known only now, and so is its exact size.
        for index in 0..self.ready.parts.len() {
            let number = u32::try_from(index + 1).map_err(Error::internal)?;
            let plan = read_json::<Plan>(&plan_path(self.dir.path(), number))?.unwrap_or_default();
            let (contents, _) = lay_out(self.dir.path(), &self.ready, number, &plan, |asset| {
                members(self.state.storage(), self.dir.path(), asset, |_, _| Ok(true))
            })?;
            self.ready.parts[index].size = contents.length();
        }
        write_json(&self.dir.path().join(SUMMARY), &self.ready)?;
        let earlier: Vec<PathBuf> = stored(root)?
            .into_iter()
            .filter(|(_, other)| (other.user, other.library) == (self.ready.user, self.ready.library))
            .map(|(dir, _)| dir)
            .collect();
        fs::rename(self.dir.keep(), root.join(self.ready.id.to_string())).map_err(Error::internal)?;
        for dir in earlier {
            fs::remove_dir_all(dir).map_err(Error::internal)?;
        }
        Ok(())
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), Error> {
    let mut file = BufWriter::new(File::create(path).map_err(Error::internal)?);
    serde_json::to_writer(&mut file, value).map_err(|error| Error::internal(io::Error::from(error)))?;
    file.flush().map_err(Error::internal)
}

/// What an archive of the export in `dir` holds of `asset`, with the hash of each: its files that are whole, in their
/// order, the picture of its edit, the sidecar and the maps of its subjects.
fn members(
    storage: &Storage,
    dir: &Path,
    asset: &Planned,
    is_whole: impl Fn(&Path, u64) -> Result<bool, Error>,
) -> Result<Vec<(Sha256, Member)>, Error> {
    let modified = DosTime::from_local(asset.captured);
    let mut members = Vec::with_capacity(asset.files.len() + 2);
    let originals = asset.files.iter().map(|file| (file, false));
    for (file, is_picture) in originals.chain(asset.picture.iter().map(|picture| (picture, true))) {
        let sha256: Sha256 = file.sha256.parse().map_err(Error::internal)?;
        let path = if is_picture { picture_path(dir, asset.id) } else { storage.original_path(sha256) };
        if is_whole(&path, file.size)? {
            let entry = Entry { name: file.path.clone(), size: file.size, modified };
            members.push((sha256, Member { source: Source::Stored { path, sha256 }, entry }));
        }
    }
    let PlannedText { path, text } = asset.sidecar.clone();
    members.push((Sha256::of(text.as_bytes()), Member::text(path, text, modified)));
    for PlannedFile { path, sha256, size } in &asset.subjects {
        let stored = subject_path(dir, sha256);
        let sha256: Sha256 = sha256.parse().map_err(Error::internal)?;
        let entry = Entry { name: path.clone(), size: *size, modified };
        members.push((sha256, Member { source: Source::Stored { path: stored, sha256 }, entry }));
    }
    Ok(members)
}

/// How part `number` of `ready` is called.
fn part_name(ready: &Ready, number: u32) -> String {
    let total = ready.parts.len();
    let width = total.to_string().len();
    format!("part-{number:0width$}-of-{total}")
}

/// The archive of `plan` in the export at `dir`, with what `members` gives for each asset and ending with the checksums
/// of its files, and what stands for its exact bytes.
fn lay_out(
    dir: &Path,
    ready: &Ready,
    number: u32,
    plan: &Plan,
    members: impl Fn(&Planned) -> Result<Vec<(Sha256, Member)>, Error>,
) -> Result<(Contents, String), Error> {
    let part = part_name(ready, number);
    let mut files = Vec::new();
    // The format `sha256sum --check` reads, run in the folder.
    let mut hashes = String::new();
    let mut add = |sha256: Sha256, member: Member| {
        let path = member.entry.name.strip_prefix(&ready.name).unwrap_or(&member.entry.name);
        hashes.extend([&sha256.to_string(), "  ", path.trim_start_matches('/'), "\n"]);
        files.push(member);
    };
    let mut names = HashSet::new();
    for asset in &plan.assets {
        for (sha256, member) in members(asset)? {
            // Only a map of a subject is in several photos.
            if names.insert(member.entry.name.clone()) {
                add(sha256, member);
            }
        }
    }
    for table in &plan.tables {
        let sha256: Sha256 = table.file.sha256.parse().map_err(Error::internal)?;
        let source = Source::Stored { path: table_path(dir, &table.lut), sha256 };
        add(sha256, Member { source, entry: table.entry(ready.created_at) });
    }
    let etag = format!("\"{}\"", Sha256::of([&part, "\n", &hashes].concat().as_bytes()));
    let made = DosTime::from_local(Some(ready.created_at));
    files.push(Member::text(format!("{}/checksums/{part}.sha256", ready.name), hashes, made));
    Ok((Contents { files, ..Contents::default() }, etag))
}

/// A part as it can be downloaded now.
#[derive(Debug)]
pub struct Archive {
    pub contents: Contents,
    /// What the archive is called.
    pub name: String,
    /// Stands for its exact bytes.
    pub etag: String,
}

/// Part `number` of the export `id` of `user`, without what they no longer see and files that are gone. One with hidden
/// photos is refused as `hidden_open` says while their area is closed.
pub async fn part(
    state: &AppState,
    user: Uuid,
    id: Uuid,
    number: u32,
    hidden_open: impl FnOnce() -> Result<(), Error>,
) -> Result<Archive, Error> {
    let not_found = || Error::not_found("export_not_found");
    let dir = state.derived().exports_dir().join(id.to_string());
    let (dir, ready, plan) = blocking(move || {
        let ready: Ready = read_json(&dir.join(SUMMARY))?.ok_or_else(not_found)?;
        if ready.user != user || ready.expires_at() <= db::now() {
            return Err(not_found());
        }
        let plan: Plan = read_json(&plan_path(&dir, number))?.ok_or_else(not_found)?;
        Ok((dir, ready, plan))
    })
    .await?;
    let with_hidden = ready.includes_hidden;
    if with_hidden {
        hidden_open()?;
    }
    let plan = state
        .store()
        .read(move |conn| {
            let mut visible = Plan::default();
            for asset in plan.assets {
                if db::assets::is_visible(conn, user, asset.id)?
                    || with_hidden && db::hidden::is_hidden(conn, user, asset.id)?
                {
                    visible.assets.push(asset);
                }
            }
            for table in plan.tables {
                if db::luts::is_visible(conn, user, &table.lut)?
                    || with_hidden && db::luts::is_hidden(conn, user, &table.lut)?
                {
                    visible.tables.push(table);
                }
            }
            Ok::<_, Error>(visible)
        })
        .await?;
    if plan.assets.is_empty() {
        return Err(not_found());
    }
    let storage = state.storage().clone();
    let laid_out = blocking(move || {
        let is_whole = |path: &Path, size| Ok(size_of(path).map_err(Error::internal)? == Some(size));
        let (contents, etag) = lay_out(&dir, &ready, number, &plan, |asset| members(&storage, &dir, asset, is_whole))?;
        Ok(Archive {
            contents: Contents {
                checksums: Checksums::kept_in(checksums_path(&dir, number)).map_err(Error::internal)?,
                mark: Some(fetched_mark(&dir, number)),
                ..contents
            },
            name: format!("{}-{}.zip", ready.name, part_name(&ready, number)),
            etag,
        })
    });
    state.storage().reach().judging(laid_out).await
}

/// `None` when there is no such file.
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, Error> {
    match fs::read(path) {
        Ok(text) => Ok(Some(serde_json::from_slice(&text).map_err(Error::internal)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::internal(error)),
    }
}

/// Deletes the export `id` of `user`, or forgets that it could not be prepared.
pub async fn delete(state: &AppState, user: Uuid, id: Uuid) -> Result<(), Error> {
    {
        let mut preparing = state.exports().preparing.lock().unwrap_or_else(PoisonError::into_inner);
        let failed =
            preparing.iter().find(|((of, _), export)| *of == user && export.id == id && export.error.is_some());
        if let Some(key) = failed.map(|(key, _)| *key) {
            preparing.remove(&key);
            return Ok(());
        }
    }
    let dir = state.derived().exports_dir().join(id.to_string());
    blocking(move || {
        let not_found = || Error::not_found("export_not_found");
        let ready: Ready = read_json(&dir.join(SUMMARY))?.ok_or_else(not_found)?;
        if ready.user != user {
            return Err(not_found());
        }
        fs::remove_dir_all(&dir).map_err(Error::internal)
    })
    .await
}

/// Deletes exports that ran out and what preparing one left behind when the server stopped.
pub(crate) async fn clean(state: &AppState) -> Result<(), Error> {
    let root = state.derived().exports_dir();
    // Whoever prepares an export holds the turn, so nobody works in a temporary directory now.
    let Ok(_turn) = state.exports().turn.try_lock() else { return Ok(()) };
    blocking(move || {
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(Error::internal(error)),
        };
        for entry in entries {
            let dir = entry.map_err(Error::internal)?.path();
            let kept = !is_temporary(&dir)
                && read_json::<Ready>(&dir.join(SUMMARY))?.is_some_and(|ready| ready.expires_at() > db::now());
            if !kept {
                fs::remove_dir_all(dir).map_err(Error::internal)?;
            }
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests;
