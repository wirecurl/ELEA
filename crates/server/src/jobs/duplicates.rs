//! Finds suggested duplicates for the assets whose perceptual hash or library changed since they were last checked, a
//! batch per run. The groups are found while others can write; a transaction only compares the members once more and
//! writes them down. Each asset is checked in one transaction, so a run that ends early leaves the rest.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::iter::Peekable;
use std::time::{Duration, Instant};

use elea_media::{MediaKind, PerceptualHash};
use rusqlite::Connection;
use uuid::Uuid;

use super::{Job, JobError, Priority};
use crate::db;
use crate::db::duplicates::{Known, Unchecked};
use crate::duplicates::{Candidate, TIMED_DISTANCE};
use crate::error::Error;
use crate::state::AppState;

#[cfg(test)]
mod corpus;
#[cfg(test)]
mod tests;

/// How many assets one run checks; a full batch queues the next run, so other jobs get their turn in between. Each run
/// reads the hashes of the whole library.
const BATCH: u32 = 1000;
/// How long a transaction takes on further assets, while nobody else can write.
const WRITING: Duration = Duration::from_millis(30);

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    run_batch(state, BATCH).await
}

async fn run_batch(state: &AppState, limit: u32) -> Result<(), JobError> {
    let batch: Vec<Unchecked> =
        state.store().read(move |conn| Ok::<_, Error>(db::duplicates::unchecked(conn, limit)?)).await?;
    let all = batch.len();
    let mut checked = 0;
    let mut search = Search::new(batch);
    loop {
        let (searched, found) = state
            .store()
            .read(move |conn| {
                let found = search.next(conn)?;
                Ok::<_, Error>((search, found))
            })
            .await?;
        if found.is_empty() {
            break;
        }
        search = searched;
        checked += check(state, found).await?;
    }
    // Without any checked, the next run would only repeat this one.
    if checked > 0 && (checked < all || all == usize::try_from(limit)?) {
        state.change(|tx| super::enqueue(tx, &Job::FindDuplicates, Priority::Backlog)).await?;
        state.jobs_queued();
    }
    Ok(())
}

/// An asset to check with those it is to be suggested with.
#[derive(Debug)]
struct Found {
    unchecked: Unchecked,
    partners: Vec<Uuid>,
}

/// Returns how many of the assets it checked; the others changed since they were found.
async fn check(state: &AppState, mut found: Vec<Found>) -> Result<usize, Error> {
    let now = db::now();
    let mut checked = 0;
    while !found.is_empty() {
        let (left, more) = state
            .change(move |tx| {
                let (began, mut checked) = (Instant::now(), 0);
                let mut left = found.into_iter();
                while began.elapsed() < WRITING
                    && let Some(Found { unchecked, partners }) = left.next()
                {
                    checked += usize::from(db::duplicates::check(tx, &unchecked, &partners, now)?);
                }
                Ok((left.collect(), checked))
            })
            .await?;
        found = left;
        checked += more;
    }
    Ok(checked)
}

/// Looks for what is to be suggested with the assets of a batch, one after the other.
struct Search {
    waiting: Peekable<std::vec::IntoIter<Unchecked>>,
    libraries: HashMap<Uuid, Library>,
    known: Known,
    /// The assets whose groups the check of those found last may change.
    affected: HashSet<Uuid>,
}

impl Search {
    fn new(batch: Vec<Unchecked>) -> Self {
        Self {
            waiting: batch.into_iter().peekable(),
            libraries: HashMap::new(),
            known: Known::new(),
            affected: HashSet::new(),
        }
    }

    /// The next assets to check, empty after the last. They end before one whose search has to see what their check
    /// changes: call it again once they are checked.
    fn next(&mut self, conn: &Connection) -> rusqlite::Result<Vec<Found>> {
        let affected: Vec<Uuid> = std::mem::take(&mut self.affected).into_iter().collect();
        self.mark(&affected, false);
        for asset in affected {
            let (members, is_full) = db::duplicates::group_of(conn, asset)?;
            self.mark(&members, is_full);
        }
        let mut found = Vec::new();
        while let Some(unchecked) = self.waiting.peek() {
            let library = match self.libraries.entry(unchecked.library) {
                Entry::Occupied(library) => library.into_mut(),
                Entry::Vacant(library) => library.insert(Library::read(conn, unchecked.library)?),
            };
            let mut affected = db::duplicates::affected(conn, unchecked.asset)?;
            let partners = match db::duplicates::candidate(conn, unchecked.asset)? {
                Some((_, own)) => {
                    let Some(nearby) = library.nearest(&own, &affected, &self.affected) else {
                        break;
                    };
                    db::duplicates::partners(conn, &own, unchecked.library, nearby.into_iter(), &mut self.known)?
                }
                None => Vec::new(),
            };
            affected.extend(&partners);
            if !affected.is_empty() {
                affected.push(unchecked.asset);
            }
            self.affected.extend(affected);
            found.extend(self.waiting.next().map(|unchecked| Found { unchecked, partners }));
        }
        Ok(found)
    }

    fn mark(&mut self, assets: &[Uuid], is_full: bool) {
        for library in self.libraries.values_mut() {
            library.mark(assets, is_full);
        }
    }
}

/// The hashed assets of a library.
struct Library {
    /// By id.
    assets: Vec<(Uuid, MediaKind, PerceptualHash)>,
    /// For each whether it is in a group that takes no more, where nothing can join it.
    is_full: Vec<bool>,
}

impl Library {
    fn read(conn: &Connection, id: Uuid) -> rusqlite::Result<Self> {
        let mut assets = db::duplicates::hashes(conn, id)?;
        assets.sort_unstable_by_key(|&(id, ..)| id);
        let is_full = vec![false; assets.len()];
        let mut library = Self { assets, is_full };
        library.mark(&db::duplicates::in_full_groups(conn, id)?, true);
        Ok(library)
    }

    fn mark(&mut self, assets: &[Uuid], is_full: bool) {
        for id in assets {
            if let Ok(place) = self.assets.binary_search_by_key(id, |&(id, ..)| id) {
                self.is_full[place] = is_full;
            }
        }
    }

    /// The assets near `own` that it may join or that may join it, nearest first and the oldest first among those as
    /// near. Full groups that its check may change, those of the assets it `affects`, count as open. `None` when the
    /// group of one near may be another once the assets found before are checked, which are `unsettled`.
    fn nearest(&self, own: &Candidate, affects: &[Uuid], unsettled: &HashSet<Uuid>) -> Option<Vec<Uuid>> {
        let mut near: Vec<(u32, Uuid)> = Vec::new();
        for (&(id, kind, phash), &is_full) in self.assets.iter().zip(&self.is_full) {
            let distance = own.phash.distance(phash);
            if distance <= TIMED_DISTANCE && kind == own.kind {
                if unsettled.contains(&id) {
                    return None;
                }
                if (!is_full || affects.contains(&id)) && id != own.id {
                    near.push((distance, id));
                }
            }
        }
        near.sort_unstable();
        Some(near.into_iter().map(|(_, id)| id).collect())
    }
}
