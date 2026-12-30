//! Looking through the files of an import: what is in them, by name, kind and hash. Nothing is kept of the bytes but
//! what Google wrote about them.
//!
//! What was found is written as it is found. A file that was not looked through to its end, as when the server
//! stopped, is started over. Nothing in a folder on the server is changed.

use std::io::{self, Read};
use std::ops::ControlFlow;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use elea_protocol::{ImportReason, ImportState};
use sha2::{Digest, Sha256 as Hasher};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::archive::{self, Failure, Head};
use super::automatic::{Described, Passed};
use super::files::{Files, Picked};
use super::place::{Place, locate};
use super::server_folder::Met;
use super::sidecar::{self, Facts, Sidecar};
use super::sniff::{self, MovieDate};
use super::{MAX_ORIGINAL, Stop, is_opened, xmp};
use crate::db;
use crate::db::import_entries::{EntryKind, NewEntry, Outcome};
use crate::db::imports::{FileKind, FoundArchive, Source};
use crate::error::Error;
use crate::ingest::MAX_SIDECAR;
use crate::state::AppState;
use crate::storage::Sha256;

/// How many single files are looked through at a time.
const GROUP: u32 = 500;
/// How many finds are written at once.
const BATCH: usize = 200;
/// The most files one import looks at, in all its archives and folders.
const MAX_ENTRIES: u64 = 1_000_000;
const CHUNK: usize = 256 * 1024;

type Found = Vec<(Uuid, NewEntry)>;

/// What looking through files told besides what is in them.
#[derive(Debug, Default)]
struct Looked {
    /// The files, each with what kept it from being read to its end.
    files: Vec<(Uuid, Option<&'static str>)>,
    /// The archives in the picked folder on the server, to be looked through next.
    archives: Vec<FoundArchive>,
    /// Whether there are more files than an import takes.
    too_many: bool,
}

/// Looks through the files that were not yet.
pub async fn run(state: &AppState, import: Uuid) -> Result<(), Stop> {
    let files = Files::of(state, import).await?;
    let passed = Passed::of(state, import).await?.map(Arc::new);
    loop {
        let visit = state.storage().reach().visit().await?;
        let sources =
            state.store().read(move |conn| Ok::<_, Error>(db::imports::unscanned(conn, import, GROUP)?)).await?;
        if sources.is_empty() {
            return Ok(());
        }
        let cleared = sources.iter().map(|source| source.id).collect::<Vec<_>>();
        state
            .store()
            .write(move |tx| {
                for file in cleared {
                    db::import_entries::clear(tx, file)?;
                }
                if db::import_entries::count(tx, import)? > MAX_ENTRIES { Err(too_many()) } else { Ok(()) }
            })
            .await?;
        let (finds, mut found) = mpsc::channel(2);
        let (from, passed) = (files.clone(), passed.clone());
        let reading = tokio::task::spawn_blocking(move || read(&from, passed.as_deref(), sources, &finds));
        while let Some(batch) = found.recv().await {
            // Dropping `found` on the way out ends the reading.
            write(state, import, batch).await?;
        }
        let looked = reading.await.map_err(Error::internal)?.map_err(|error| files.unavailable(error))?;
        if looked.too_many {
            return Err(too_many().into());
        }
        // What is broken only because a share went away is looked at again.
        state.storage().reach().still(visit).await?;
        let now = db::now();
        state
            .store()
            .write(move |tx| {
                Ok::<_, Error>(db::imports::record_scanned(tx, import, &looked.files, &looked.archives, now)?)
            })
            .await?;
    }
}

fn too_many() -> Error {
    Error::conflict("import_too_many_files", "an import looks at a million files")
}

async fn write(state: &AppState, import: Uuid, batch: Found) -> Result<(), Stop> {
    let written = state
        .store()
        .write(move |tx| {
            if !db::imports::is(tx, import, ImportState::Scanning)? {
                return Ok(false);
            }
            db::import_entries::insert(tx, import, &batch)?;
            Ok::<_, Error>(true)
        })
        .await?;
    if written { Ok(()) } else { Err(Stop::Asked) }
}

/// Reads the files. Blocks.
fn read(
    from: &Files,
    passed: Option<&Passed>,
    sources: Vec<Source>,
    finds: &mpsc::Sender<Found>,
) -> io::Result<Looked> {
    let mut reader = Reader { head: Vec::with_capacity(sniff::HEAD), buffer: vec![0; CHUNK] };
    let mut batch = Vec::new();
    let mut looked = Looked::default();
    for source in sources {
        let mut stopped = false;
        let mut keep = |entry: Option<NewEntry>| {
            batch.extend(entry.map(|entry| (source.id, entry)));
            if batch.len() >= BATCH && finds.blocking_send(std::mem::take(&mut batch)).is_err() {
                stopped = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        };
        let problem = match source.kind {
            FileKind::File => {
                let mut file = from.open(source.id, source.name.clone().into_bytes())?;
                let size = file.metadata()?.len();
                let head =
                    Head { position: 0, name: source.name, size, modified_at: source.modified_at, obstacle: None };
                // Whether the walk goes on is told by `stopped`.
                let _ = keep(reader.look(&head, None, &mut file));
                None
            }
            FileKind::Archive => {
                let file = from.open(source.id, source.name.clone().into_bytes())?;
                let walked = archive::walk(file, &|_| true, &mut |head, content| {
                    keep(reader.look(&head, Some(&source.name), content))
                });
                match walked {
                    Ok(()) => None,
                    Err(Failure::Broken(error)) => {
                        tracing::warn!(file = %source.id, %error, "an archive of an import cannot be read to its end");
                        Some("broken")
                    }
                    Err(Failure::Excessive) => Some("excessive"),
                    Err(Failure::Unavailable(error)) => return Err(error),
                }
            }
            FileKind::Folder => {
                // An import of uploads has none.
                if let Files::OnServer(picked) = from {
                    reader.look_into(picked, passed, &mut looked, &mut keep)?;
                }
                None
            }
        };
        if stopped {
            return Ok(Looked::default());
        }
        looked.files.push((source.id, problem));
    }
    // Nobody receives any more when the import was stopped.
    let _ = finds.blocking_send(batch);
    Ok(looked)
}

struct Reader {
    head: Vec<u8>,
    buffer: Vec<u8>,
}

/// What reading a file's bytes told.
struct Digested {
    size: u64,
    kind: EntryKind,
    sha256: Sha256,
    dated: bool,
}

impl Reader {
    /// Looks through the folder picked on the server.
    fn look_into(
        &mut self,
        picked: &Picked,
        passed: Option<&Passed>,
        looked: &mut Looked,
        keep: &mut dyn FnMut(Option<NewEntry>) -> ControlFlow<()>,
    ) -> io::Result<()> {
        let mut position = 0;
        let shown = |path: &Path| path.strip_prefix(picked.base()).unwrap_or(path).to_owned();
        let enters = |path: &Path| locate(&shown(path).to_string_lossy(), None) != Place::Litter;
        let is_archive = |path: &Path| {
            let name = path.to_str();
            path.parent() == Some(&picked.folder) && name.is_some_and(is_opened)
        };
        let mut described = Described::default();
        if let Some(passed) = passed {
            picked.root.walk(&picked.folder, &enters, &mut |path, met| {
                let below = shown(path);
                if let Met::File { size, modified_at } = met
                    && !is_archive(path)
                    && let Place::At(at) = locate(&below.to_string_lossy(), None)
                {
                    described.note(passed, at, below.as_os_str().as_bytes(), size, modified_at);
                }
                ControlFlow::Continue(())
            })?;
        }
        let skips = |path: &Path, below: &Path, size, modified_at| {
            let Some(passed) = passed else { return false };
            let together = match locate(&below.to_string_lossy(), None) {
                Place::At(at) if !is_archive(path) => described.passes(passed, &at.directory, modified_at),
                _ => None,
            };
            together.unwrap_or_else(|| passed.has(below.as_os_str().as_bytes(), size, modified_at))
        };
        picked.root.walk(&picked.folder, &enters, &mut |path, met| {
            let below = shown(path);
            let name = below.to_string_lossy().into_owned();
            let head = |size, modified_at, obstacle| Head { position, name: name.clone(), size, modified_at, obstacle };
            let entry = match met {
                Met::File { size, modified_at } => {
                    if skips(path, &below, size, modified_at) {
                        return ControlFlow::Continue(());
                    }
                    if is_archive(path) {
                        looked.archives.push(FoundArchive { name, size, modified_at });
                        return ControlFlow::Continue(());
                    }
                    match picked.root.open(path) {
                        Ok(mut file) => self.look(&head(size, modified_at, None), None, &mut file),
                        Err(_) => {
                            self.look(&head(size, modified_at, Some(ImportReason::Broken)), None, &mut io::empty())
                        }
                    }
                }
                Met::Link => self.look(&head(0, None, Some(ImportReason::Link)), None, &mut io::empty()),
                Met::Closed => self
                    .look(&head(0, None, Some(ImportReason::Broken)), None, &mut io::empty())
                    .map(|entry| NewEntry { end: Some((Outcome::Failed, ImportReason::Broken)), ..entry }),
            };
            position += 1;
            looked.too_many = position.unsigned_abs() > MAX_ENTRIES;
            if looked.too_many {
                return ControlFlow::Break(());
            }
            keep(entry.map(|entry| {
                let bytes = below.as_os_str().as_bytes();
                NewEntry { raw_path: (entry.path.as_bytes() != bytes).then(|| bytes.to_vec()), ..entry }
            }))
        })
    }

    /// What a file is; `None` for one nobody would miss.
    fn look(&mut self, head: &Head, archive: Option<&str>, content: &mut dyn Read) -> Option<NewEntry> {
        let located = match locate(&head.name, archive) {
            Place::At(located) => Ok(located),
            Place::Litter => return None,
            Place::Outside => Err(ImportReason::UnsafePath),
        };
        let named = sniff::by_name(&head.name);
        let (obstacle, (path, directory, name)) = match located {
            Ok(at) => (head.obstacle, (at.path, at.directory, at.name)),
            Err(reason) => (Some(reason), (super::place::shown(&head.name), String::new(), String::new())),
        };
        let mut entry = NewEntry {
            position: head.position,
            path,
            raw_path: None,
            directory,
            name,
            kind: named,
            size: head.size,
            modified_at: head.modified_at,
            sha256: None,
            facts: None,
            beside: None,
            dated: None,
            end: obstacle.map(|reason| (ended(reason, named), reason)),
        };
        if entry.end.is_some() {
            return Some(entry);
        }
        let end = |reason| Some((ended(reason, named), reason));
        if head.size == 0 {
            entry.end = end(ImportReason::Empty);
        } else if head.size > MAX_ORIGINAL {
            entry.end = end(ImportReason::TooLarge);
        } else if named == EntryKind::Xmp {
            self.head.clear();
            match content.take(MAX_SIDECAR + 1).read_to_end(&mut self.head) {
                Ok(read) if read as u64 > MAX_SIDECAR => entry.end = end(ImportReason::TooLarge),
                Ok(_) => (entry.sha256, entry.beside) = (Some(Sha256::of(&self.head)), xmp::beside(&self.head)),
                Err(_) => entry.end = end(ImportReason::Broken),
            }
        } else if sidecar::is_description(&entry.name) && head.size <= sidecar::MAX_BYTES {
            match self.describe(content) {
                Ok(Some((kind, facts))) => (entry.kind, entry.facts) = (kind, Some(facts)),
                Ok(None) => entry.end = end(ImportReason::NotMedia),
                Err(_) => entry.end = end(ImportReason::Broken),
            }
        } else {
            match self.digest(&entry.name, content) {
                Ok(Some(digested)) => {
                    entry.kind = digested.kind;
                    entry.size = digested.size;
                    entry.sha256 = Some(digested.sha256);
                    entry.dated = Some(digested.dated);
                }
                Ok(None) => {
                    let archive = sniff::is_archive(&entry.name);
                    entry.kind = EntryKind::Other;
                    entry.end = Some((
                        Outcome::Skipped,
                        if archive { ImportReason::ArchiveInside } else { ImportReason::NotMedia },
                    ));
                }
                Err(_) => entry.end = end(ImportReason::Broken),
            }
        }
        Some(entry)
    }

    fn describe(&mut self, content: &mut dyn Read) -> io::Result<Option<(EntryKind, Facts)>> {
        self.head.clear();
        content.take(sidecar::MAX_BYTES).read_to_end(&mut self.head)?;
        Ok(sidecar::parse(&self.head).map(|sidecar| match sidecar {
            Sidecar::Media(facts) => (EntryKind::Sidecar, *facts),
            Sidecar::Album(title) => (EntryKind::Album, Facts { title: Some(title), ..Facts::default() }),
        }))
    }

    /// Hashes a photo or video; `None` for anything else, which is not read to its end.
    fn digest(&mut self, name: &str, content: &mut dyn Read) -> io::Result<Option<Digested>> {
        self.head.clear();
        (&mut *content).take(sniff::HEAD as u64).read_to_end(&mut self.head)?;
        let kind = sniff::kind_of(&self.head, name);
        if !matches!(kind, EntryKind::Photo | EntryKind::Video) {
            return Ok(None);
        }
        let (mut hasher, mut size, mut movie) = (Hasher::new(), self.head.len() as u64, MovieDate::default());
        hasher.update(&self.head);
        movie.feed(&self.head);
        loop {
            let read = match content.read(&mut self.buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            hasher.update(&self.buffer[..read]);
            movie.feed(&self.buffer[..read]);
            size += read as u64;
        }
        let dated = if kind == EntryKind::Video { movie.is_dated() } else { sniff::photo_is_dated(&self.head) };
        Ok(Some(Digested { size, kind, sha256: Sha256::finish(hasher), dated }))
    }
}

/// A photo or video that cannot be read failed; other files were never meant to come in.
fn ended(reason: ImportReason, kind: EntryKind) -> Outcome {
    let media = matches!(kind, EntryKind::Photo | EntryKind::Video);
    if media && !matches!(reason, ImportReason::Link | ImportReason::UnsafePath) {
        Outcome::Failed
    } else {
        Outcome::Skipped
    }
}
