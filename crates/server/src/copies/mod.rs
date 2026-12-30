//! Copies of photos and videos that users pass on to others. An order is kept in memory and its files in a directory of
//! their own, both only for as long as somebody asks for them: neither outlasts the server.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use elea_media::TextLine;
use elea_protocol::{CopyProgress, PhotoEdit};
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use crate::downloads::zip::{DosTime, Entry};
use crate::downloads::{File, Source};
use crate::error::Error;
use crate::export::names::Name;
use crate::state::AppState;
use crate::storage::Sha256;

pub mod subject;

const COPIES_PER_USER: usize = 4;
/// The most bytes of all copies of a user.
const MAX_BYTES: u64 = 4 << 30;
/// Copies nobody asks for any longer are not made to the end.
const PATIENCE: Duration = Duration::from_secs(2 * 60);
/// How long finished copies wait to be fetched again.
const LIFETIME: Duration = Duration::from_secs(10 * 60);

/// The copies users ordered.
#[derive(Debug, Default)]
pub struct Copies(Mutex<HashMap<Uuid, Copy>>);

/// What a user wants copies of, and how.
#[derive(Debug, Clone)]
pub struct Order {
    pub user: Uuid,
    pub longest_side: Option<u32>,
    pub keep_place: bool,
    pub text: Option<TextLine>,
    /// The states to copy a single photo in; none for photos and videos as they show.
    pub versions: Vec<PhotoEdit>,
}

/// What one copy is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub asset: Uuid,
    /// Its place among the [`Order::versions`]; `None` for the asset as it shows.
    pub version: Option<usize>,
}

#[derive(Debug)]
struct Copy {
    order: Arc<Order>,
    total: usize,
    /// Those that are left, the next one first.
    waiting: VecDeque<Item>,
    /// How many of them were looked at in a row whose video is still being made.
    awaited: usize,
    /// The videos that cannot be copied as they were recorded.
    light_only: HashSet<Uuid>,
    /// The one being made.
    current: Option<Item>,
    made: Vec<Made>,
    failed: Vec<Item>,
    names: HashSet<String>,
    /// Gone once the copies were given up.
    files: Result<Arc<TempDir>, Stop>,
    asked: Instant,
    /// Dropped with the copy, which ends the work on it.
    alive: watch::Sender<()>,
}

/// A copy that can be fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub item: Item,
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mime_type: &'static str,
    /// The wall-clock time where it was taken, in seconds.
    pub captured_local: Option<i64>,
}

impl Made {
    /// As an archive holds it.
    pub fn file(self) -> File {
        // Another file never gets the same path, so that tells it from others as its hash would.
        let sha256 = Sha256::of(self.path.as_os_str().as_encoded_bytes());
        let entry = Entry { name: self.name, size: self.size, modified: DosTime::from_local(self.captured_local) };
        File { source: Source::Stored { path: self.path, sha256 }, entry }
    }
}

/// Why no more copies are made for an order, and those made are gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    NoSpace,
    TooLarge,
    /// The originals are out of reach.
    Away,
}

impl From<Stop> for Error {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::NoSpace => Self::InsufficientStorage,
            Stop::Away => Self::OriginalsAway,
            Stop::TooLarge => Self::bad_request("copy_too_large", "the copies of the user hold more than 4 GiB"),
        }
    }
}

/// The next copy to make.
#[derive(Debug)]
pub struct Next {
    pub order: Arc<Order>,
    pub item: Item,
    /// It is a video that is known not to be copied as it was recorded.
    pub light_only: bool,
    pub files: Arc<TempDir>,
    /// How many bytes it may have.
    pub left: u64,
    alive: watch::Receiver<()>,
}

impl Next {
    /// Completes once nobody wants the copy any longer.
    pub async fn unwanted(&self) {
        let mut alive = self.alive.clone();
        while alive.changed().await.is_ok() {}
    }
}

/// What came of the work on one copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Made {
        path: PathBuf,
        name: Name,
        size: u64,
        mime_type: &'static str,
        captured_local: Option<i64>,
    },
    /// What it is made from is still being made itself: the light version when nothing else will do.
    Awaited {
        light_only: bool,
    },
    Failed,
    Stopped(Stop),
}

/// When to go on with the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    AtOnce,
    /// All that is left has to wait.
    Later,
    Never,
}

impl Copies {
    fn lock(&self) -> MutexGuard<'_, HashMap<Uuid, Copy>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes an order for `assets`, each in all versions if there are any, whose copies go to `files`; `None` when the
    /// user has too many.
    pub fn create(&self, order: Order, assets: Vec<Uuid>, files: TempDir) -> Option<Uuid> {
        let mut copies = self.lock();
        if copies.values().filter(|copy| copy.order.user == order.user).count() >= COPIES_PER_USER {
            return None;
        }
        let id = Uuid::now_v7();
        let versions: Vec<_> =
            if order.versions.is_empty() { vec![None] } else { (0..order.versions.len()).map(Some).collect() };
        let items = |asset| versions.iter().map(move |&version| Item { asset, version });
        let waiting: VecDeque<_> = assets.into_iter().flat_map(items).collect();
        let copy = Copy {
            order: Arc::new(order),
            total: waiting.len(),
            waiting,
            awaited: 0,
            light_only: HashSet::new(),
            current: None,
            made: Vec::new(),
            failed: Vec::new(),
            names: HashSet::new(),
            files: Ok(Arc::new(files)),
            asked: Instant::now(),
            alive: watch::Sender::new(()),
        };
        copies.insert(id, copy);
        Some(id)
    }

    /// Looks at the order `id` of `user`, who thereby still wants it.
    fn ask<T>(&self, user: Uuid, id: Uuid, look: impl FnOnce(&Copy) -> Result<T, Error>) -> Result<T, Error> {
        let mut copies = self.lock();
        let copy = copies.get_mut(&id).filter(|copy| copy.order.user == user).ok_or_else(not_found)?;
        copy.asked = Instant::now();
        look(copy)
    }

    pub fn progress(&self, user: Uuid, id: Uuid) -> Result<CopyProgress, Error> {
        self.ask(user, id, |copy| {
            copy.files.as_ref().map_err(|stop| *stop)?;
            let count = |count| u32::try_from(count).map_err(Error::internal);
            let (assets, versions): (Vec<Item>, Vec<Item>) =
                copy.failed.iter().copied().partition(|item| item.version.is_none());
            Ok(CopyProgress {
                total: count(copy.total)?,
                made: count(copy.made.len())?,
                failed: assets.into_iter().map(|item| item.asset).collect(),
                failed_versions: versions
                    .into_iter()
                    .filter_map(|item| item.version)
                    .map(count)
                    .collect::<Result<_, _>>()?,
            })
        })
    }

    /// All copies once every one was made that can be, with the directory that holds them.
    pub fn all(&self, user: Uuid, id: Uuid) -> Result<(Vec<Made>, Arc<TempDir>), Error> {
        self.ask(user, id, |copy| {
            let files = copy.files.as_ref().map_err(|stop| *stop)?;
            if copy.is_done() { Ok((copy.made.clone(), Arc::clone(files))) } else { Err(not_ready()) }
        })
    }

    /// One of the copies, as soon as it is made.
    pub fn one(&self, user: Uuid, id: Uuid, item: Item) -> Result<Made, Error> {
        self.ask(user, id, |copy| {
            copy.files.as_ref().map_err(|stop| *stop)?;
            if let Some(made) = copy.made.iter().find(|made| made.item == item) {
                return Ok(made.clone());
            }
            let waits = copy.current == Some(item) || copy.waiting.contains(&item);
            Err(if waits { not_ready() } else { Error::not_found("asset_not_found") })
        })
    }

    /// Gives up the order. Its files go with it, which blocks.
    pub fn remove(&self, user: Uuid, id: Uuid) -> Result<(), Error> {
        let mut copies = self.lock();
        if copies.get(&id).is_none_or(|copy| copy.order.user != user) {
            return Err(not_found());
        }
        let removed = copies.remove(&id);
        drop(copies);
        drop(removed);
        Ok(())
    }

    /// When to look again whether anybody still wants the order; `None` once it is gone, with its files, which blocks.
    fn expire(&self, id: Uuid) -> Option<Instant> {
        let mut copies = self.lock();
        let expires = copies.get(&id)?.expires();
        if expires > Instant::now() {
            return Some(expires);
        }
        let removed = copies.remove(&id);
        drop(copies);
        drop(removed);
        None
    }

    /// The next copy to make of the order; `None` when there is none or nobody wants it any longer.
    pub fn next(&self, id: Uuid) -> Option<Next> {
        let mut copies = self.lock();
        let left = |copies: &HashMap<Uuid, Copy>, user| {
            let of_user = copies.values().filter(|copy| copy.order.user == user);
            MAX_BYTES.saturating_sub(of_user.flat_map(|copy| &copy.made).map(|made| made.size).sum())
        };
        let left = left(&copies, copies.get(&id)?.order.user);
        let copy = copies.get_mut(&id)?;
        // The one it was at brought the job down.
        copy.failed.extend(copy.current.take());
        let files = Arc::clone(copy.files.as_ref().ok()?);
        let item = copy.waiting.pop_front()?;
        copy.current = Some(item);
        let (order, light_only) = (Arc::clone(&copy.order), copy.light_only.contains(&item.asset));
        Some(Next { order, item, light_only, files, left, alive: copy.alive.subscribe() })
    }

    /// Notes what came of the copy that [`next`](Self::next) gave. The files of an order that is given up go, which
    /// blocks.
    pub fn record(&self, id: Uuid, outcome: Outcome) -> Then {
        let mut copies = self.lock();
        let Some(copy) = copies.get_mut(&id) else { return Then::Never };
        let Some(item) = copy.current.take() else { return Then::Never };
        if !matches!(outcome, Outcome::Awaited { .. }) {
            copy.awaited = 0;
        }
        match outcome {
            Outcome::Made { path, name, size, mime_type, captured_local } => {
                let name = name.unique(&mut copy.names);
                copy.made.push(Made { item, path, name, size, mime_type, captured_local });
            }
            Outcome::Awaited { light_only } => {
                copy.awaited += 1;
                if light_only {
                    copy.light_only.insert(item.asset);
                }
                copy.waiting.push_back(item);
            }
            Outcome::Failed => copy.failed.push(item),
            Outcome::Stopped(stop) => {
                copy.waiting.clear();
                copy.made.clear();
                let files = std::mem::replace(&mut copy.files, Err(stop));
                drop(copies);
                drop(files);
                return Then::Never;
            }
        }
        if copy.waiting.is_empty() {
            Then::Never
        } else if copy.awaited >= copy.waiting.len() {
            Then::Later
        } else {
            Then::AtOnce
        }
    }
}

impl Copy {
    fn is_done(&self) -> bool {
        self.current.is_none() && self.waiting.is_empty()
    }

    fn expires(&self) -> Instant {
        self.asked + if self.is_done() { LIFETIME } else { PATIENCE }
    }
}

/// Removes the order `id` once nobody asks for it any longer.
pub async fn expire(state: AppState, id: Uuid) {
    loop {
        let copies = state.clone();
        match tokio::task::spawn_blocking(move || copies.copies().expire(id)).await {
            Ok(Some(at)) => tokio::time::sleep_until(at).await,
            Ok(None) => return,
            Err(error) => return tracing::error!(%error, "copies nobody wants stay"),
        }
    }
}

fn not_found() -> Error {
    Error::not_found("copy_not_found")
}

fn not_ready() -> Error {
    Error::client(axum::http::StatusCode::NOT_FOUND, "not_ready", "the copy is not made yet")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use elea_protocol::CopyProgress;
    use tempfile::TempDir;
    use tokio::time::Instant;
    use uuid::Uuid;

    use super::{Copies, LIFETIME, MAX_BYTES, Order, Outcome, PATIENCE, Stop, Then};
    use crate::export::names::Name;

    struct Ordered {
        copies: Copies,
        user: Uuid,
        id: Uuid,
        path: PathBuf,
        assets: Vec<Uuid>,
    }

    fn order(user: Uuid) -> Order {
        Order { user, longest_side: None, keep_place: false, text: None, versions: Vec::new() }
    }

    fn files() -> TempDir {
        tempfile::tempdir().expect("a temporary directory")
    }

    fn ordered(count: usize) -> Ordered {
        let (copies, user, files) = (Copies::default(), Uuid::now_v7(), files());
        let assets: Vec<_> = (0..count).map(|_| Uuid::now_v7()).collect();
        let path = files.path().to_owned();
        let id = copies.create(order(user), assets.clone(), files).expect("an order");
        Ordered { copies, user, id, path, assets }
    }

    fn made(size: u64) -> Outcome {
        let name = Name { stem: "a".into(), extension: Some("jpg".into()) };
        Outcome::Made { path: "a.jpg".into(), name, size, mime_type: "image/jpeg", captured_local: None }
    }

    #[tokio::test(start_paused = true)]
    async fn copies_nobody_asks_for_are_given_up_and_finished_ones_wait_longer() {
        let Ordered { copies, user, id, path, .. } = ordered(1);
        assert_eq!(copies.expire(id), Some(Instant::now() + PATIENCE));
        for _ in 0..3 {
            tokio::time::advance(PATIENCE / 2).await;
            copies.progress(user, id).expect("still wanted");
        }
        let next = copies.next(id).expect("a copy to make");
        assert_eq!(copies.record(id, made(1)), Then::Never);
        assert_eq!(copies.expire(id), Some(Instant::now() + LIFETIME));

        tokio::time::advance(LIFETIME).await;

        assert_eq!(copies.expire(id), None);
        assert_eq!(copies.progress(user, id).expect_err("gone").to_string(), "copy_not_found: not found");
        // Whoever is at the files still has them.
        assert!(path.exists());
        drop(next);
        assert!(!path.exists());
    }

    #[tokio::test(start_paused = true)]
    async fn the_work_on_copies_nobody_asks_for_ends() {
        let Ordered { copies, id, .. } = ordered(2);
        let next = copies.next(id).expect("a copy to make");
        tokio::time::timeout(Duration::from_millis(1), next.unwanted()).await.expect_err("it is wanted");

        tokio::time::advance(PATIENCE).await;
        assert_eq!(copies.expire(id), None);

        next.unwanted().await;
        assert_eq!(copies.record(id, made(1)), Then::Never);
        assert!(copies.next(id).is_none());
    }

    #[test]
    fn a_user_has_a_limited_number_of_orders_and_of_bytes() {
        let Ordered { copies, user, id, path, assets } = ordered(2);
        let ben = Uuid::now_v7();
        let others: Vec<_> = (1..super::COPIES_PER_USER)
            .map(|_| copies.create(order(user), vec![assets[0]], files()).expect("an order"))
            .collect();
        assert_eq!(copies.create(order(user), vec![assets[0]], files()), None);
        let of_ben = copies.create(order(ben), vec![assets[0]], files()).expect("those of others do not count");

        assert_eq!(copies.next(id).expect("a copy to make").left, MAX_BYTES);
        assert_eq!(copies.record(id, made(MAX_BYTES - 10)), Then::AtOnce);
        assert_eq!(copies.next(others[0]).expect("a copy to make").left, 10, "all orders count together");
        assert_eq!(copies.next(of_ben).expect("a copy to make").left, MAX_BYTES);

        copies.next(id).expect("a copy to make");
        assert_eq!(copies.record(id, Outcome::Stopped(Stop::TooLarge)), Then::Never);
        assert_eq!(
            copies.progress(user, id).expect_err("given up").to_string().split(':').next(),
            Some("copy_too_large")
        );
        assert!(!path.exists());
        assert!(copies.next(id).is_none());
    }

    #[test]
    fn what_waits_for_a_video_lets_the_others_go_first() {
        let Ordered { copies, user, id, assets, .. } = ordered(3);
        let next = || {
            let next = copies.next(id).expect("a copy to make");
            (next.item.asset, next.light_only)
        };

        assert_eq!(next(), (assets[0], false));
        assert_eq!(copies.record(id, Outcome::Awaited { light_only: true }), Then::AtOnce);
        assert_eq!(next(), (assets[1], false));
        assert_eq!(copies.record(id, made(1)), Then::AtOnce);
        assert_eq!(next(), (assets[2], false));
        assert_eq!(copies.record(id, Outcome::Awaited { light_only: false }), Then::AtOnce);
        assert_eq!(next(), (assets[0], true));
        assert_eq!(copies.record(id, Outcome::Awaited { light_only: false }), Then::Later, "both wait");
        assert_eq!(next(), (assets[2], false));
        assert_eq!(copies.record(id, made(1)), Then::AtOnce);
        assert_eq!(next(), (assets[0], true));
        assert_eq!(copies.record(id, made(1)), Then::Never);

        let names: Vec<_> = copies.all(user, id).expect("all").0.into_iter().map(|made| made.name).collect();
        assert_eq!(names, ["a.jpg", "a (2).jpg", "a (3).jpg"]);
    }

    #[test]
    fn a_photo_that_brings_the_job_down_is_not_tried_again() {
        let Ordered { copies, user, id, assets, .. } = ordered(2);
        assert_eq!(copies.next(id).expect("a copy to make").item.asset, assets[0]);

        assert_eq!(copies.next(id).expect("a copy to make").item.asset, assets[1]);
        copies.record(id, made(1));

        let progress = copies.progress(user, id).expect("progress");
        assert_eq!(progress, CopyProgress { total: 2, made: 1, failed: vec![assets[0]], failed_versions: Vec::new() });
    }
}
