//! Whether the directory of the originals is within reach.
//!
//! A share that is gone answers with errors, or not at all: a hard NFS mount lets everybody wait who touches it. So a
//! thread of its own, outside the pool that also serves the database, looks at the directory again and again, and
//! whoever wants an original asks here first. After [`Pace::patience`] without an answer the originals count as away;
//! until then whoever asks waits without holding a thread, as disks that slept take a while to start.

use std::error::Error as StdError;
use std::fmt;
use std::io;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::error::Error;
use crate::space::Disk;

/// How the directory is watched.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// How often to look while it is there.
    pub check: Duration,
    /// How often to look whether it is back.
    pub recheck: Duration,
    /// Once a look takes this long, nobody else touches the directory until it ends.
    pub slow: Duration,
    /// Once a look takes this long, the originals are away.
    pub patience: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            check: Duration::from_secs(10),
            recheck: Duration::from_secs(5),
            slow: Duration::from_secs(2),
            patience: Duration::from_secs(30),
        }
    }
}

/// The error of work that needs the originals while they are out of reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Away;

impl fmt::Display for Away {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the directory of the originals is out of reach")
    }
}

impl StdError for Away {}

impl From<Away> for io::Error {
    fn from(away: Away) -> Self {
        Self::other(away)
    }
}

/// Whether `cause`, or what caused it, is that the originals are out of reach.
pub fn is_away(cause: &(dyn StdError + 'static)) -> bool {
    let mut next = Some(cause);
    while let Some(error) = next {
        if error.is::<Away>() || matches!(error.downcast_ref(), Some(Error::OriginalsAway)) {
            return true;
        }
        if let Some(Error::Internal(inner)) = error.downcast_ref() {
            return is_away(&**inner);
        }
        // An `io::Error` made from another error does not name that one as its source.
        if let Some(inner) = error.downcast_ref::<io::Error>().and_then(io::Error::get_ref) {
            return is_away(inner);
        }
        next = error.source();
    }
    false
}

/// Tells whether the originals are within reach, cheap to clone. Beside the database they always are.
#[derive(Debug, Clone, Default)]
pub struct Reach(Option<Arc<Watched>>);

#[derive(Debug)]
struct Watched {
    seen: watch::Receiver<Seen>,
    /// Has the thread look at once. The thread ends when this is dropped.
    ask: mpsc::Sender<()>,
    pace: Pace,
}

/// What the thread knows.
#[derive(Debug, Clone, Copy)]
struct Seen {
    /// How the last look ended.
    here: bool,
    /// When a look last found the originals.
    found_at: Instant,
    /// The disk they were on then.
    disk: Disk,
    /// When the look began that is not over yet.
    looking_since: Option<Instant>,
    begun: u64,
    ended: u64,
    /// How often the originals went away.
    losses: u64,
}

/// The originals were within reach when this was given out.
#[derive(Debug, Clone, Copy)]
pub struct Visit {
    losses: u64,
}

impl Reach {
    /// Watches a directory that is within reach now, on `disk`. `look` fails when it is not, and may block for ever.
    pub fn watch(disk: Disk, look: impl Fn() -> io::Result<Disk> + Send + 'static, pace: Pace) -> io::Result<Self> {
        let start =
            Seen { here: true, found_at: Instant::now(), disk, looking_since: None, begun: 0, ended: 0, losses: 0 };
        let (sender, seen) = watch::channel(start);
        let (ask, asked) = mpsc::channel();
        std::thread::Builder::new().name("originals".to_owned()).spawn(move || {
            loop {
                let wait = if sender.borrow().here { pace.check } else { pace.recheck };
                if asked.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
                // One look answers everybody who asked until it begins.
                while asked.try_recv().is_ok() {}
                sender.send_modify(|seen| {
                    seen.begun += 1;
                    seen.looking_since = Some(Instant::now());
                });
                let found = look();
                sender.send_modify(|seen| seen.end(found, pace));
            }
        })?;
        Ok(Self(Some(Arc::new(Watched { seen, ask, pace }))))
    }

    /// Whether they lie elsewhere than the database and may go away.
    pub fn is_watched(&self) -> bool {
        self.0.is_some()
    }

    /// Whether the originals are within reach, as far as is known now.
    pub fn is_here(&self) -> bool {
        self.0.as_ref().is_none_or(|watched| watched.seen.borrow().is_here(watched.pace))
    }

    /// The disk they are on, as last seen; nobody has to wait for a share to learn how full it is.
    pub fn disk(&self) -> Option<Disk> {
        let seen = *self.0.as_ref()?.seen.borrow();
        self.is_here().then_some(seen.disk)
    }

    /// For how long they have been out of reach.
    pub fn away_for(&self) -> Option<Duration> {
        let watched = self.0.as_ref()?;
        let seen = *watched.seen.borrow();
        (!seen.is_here(watched.pace)).then(|| seen.found_at.elapsed())
    }

    /// Waits while it is open whether the originals are within reach.
    pub async fn visit(&self) -> Result<Visit, Away> {
        let Some(watched) = &self.0 else { return Ok(Visit { losses: 0 }) };
        let pace = watched.pace;
        let mut seen = watched.seen.clone();
        loop {
            let now = *seen.borrow_and_update();
            if !now.is_here(pace) {
                return Err(Away);
            }
            let Some(looking) = now.looking_since.map(|since| since.elapsed()).filter(|&looking| looking >= pace.slow)
            else {
                return Ok(Visit { losses: now.losses });
            };
            let changed = tokio::time::timeout(pace.patience.saturating_sub(looking), seen.changed()).await;
            if !matches!(changed, Ok(Ok(()))) {
                return Err(Away);
            }
        }
    }

    /// Looks again now, and fails unless the originals are there and were at every look since `visit`.
    pub async fn still(&self, visit: Visit) -> Result<(), Away> {
        let Some(watched) = &self.0 else { return Ok(()) };
        let mut seen = watched.seen.clone();
        // A look that runs already may have begun before what the caller saw.
        let next = seen.borrow_and_update().begun + 1;
        watched.ask.send(()).map_err(|_| Away)?;
        let done = tokio::time::timeout(watched.pace.patience, seen.wait_for(|seen| seen.ended >= next)).await;
        match done {
            Ok(Ok(seen)) if seen.here && seen.losses == visit.losses => Ok(()),
            _ => Err(Away),
        }
    }

    /// Completes once the originals are out of reach.
    pub async fn gone(&self) {
        let Some(watched) = &self.0 else { return std::future::pending().await };
        let patience = watched.pace.patience;
        let mut seen = watched.seen.clone();
        loop {
            let now = *seen.borrow_and_update();
            if !now.is_here(watched.pace) {
                return;
            }
            let changed = match now.looking_since {
                Some(since) => {
                    let left = patience.saturating_sub(since.elapsed());
                    tokio::time::timeout(left, seen.changed()).await.unwrap_or(Ok(()))
                }
                None => seen.changed().await,
            };
            if changed.is_err() {
                return;
            }
        }
    }

    /// Does `work` on the originals and gives it up once they are out of reach. When it fails and they are, that is why.
    pub async fn using<T, E: From<Away>>(&self, work: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        let visit = self.visit().await?;
        let done = self.unless_gone(work).await?;
        if done.is_err() {
            self.still(visit).await?;
        }
        done
    }

    /// Like [`using`](Self::using), for work that finds out which originals there are, or stores one: what comes of it
    /// counts only if they were within reach all along.
    pub async fn judging<T, E: From<Away>>(&self, work: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        let visit = self.visit().await?;
        let done = self.unless_gone(work).await?;
        self.still(visit).await?;
        done
    }

    async fn unless_gone<T>(&self, work: impl Future<Output = T>) -> Result<T, Away> {
        tokio::select! {
            biased;
            done = work => Ok(done),
            () = self.gone() => Err(Away),
        }
    }

    /// Keeps `value`, such as an open file, so that dropping it holds up no other task: closing a file writes what is
    /// left of it, and a share that does not answer lets that wait as well.
    pub fn aside<T: Send + 'static>(&self, value: T) -> Aside<T> {
        Aside { value: Some(value), elsewhere: self.0.is_some() }
    }
}

/// What [`Reach::aside`] keeps.
#[derive(Debug)]
pub struct Aside<T: Send + 'static> {
    /// Empty only while it is dropped.
    value: Option<T>,
    elsewhere: bool,
}

impl<T: Send + 'static> Aside<T> {
    /// The value, for whoever may be held up.
    pub fn into_inner(mut self) -> T {
        match self.value.take() {
            Some(value) => value,
            None => unreachable!("the value is there until this is dropped"),
        }
    }
}

impl<T: Send + 'static> Deref for Aside<T> {
    type Target = T;

    fn deref(&self) -> &T {
        match &self.value {
            Some(value) => value,
            None => unreachable!("the value is there until this is dropped"),
        }
    }
}

impl<T: Send + 'static> DerefMut for Aside<T> {
    fn deref_mut(&mut self) -> &mut T {
        match &mut self.value {
            Some(value) => value,
            None => unreachable!("the value is there until this is dropped"),
        }
    }
}

impl<T: Send + 'static> Drop for Aside<T> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take()
            && self.elsewhere
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn_blocking(move || drop(value));
        }
    }
}

impl Seen {
    fn is_here(&self, pace: Pace) -> bool {
        self.here && self.looking_since.is_none_or(|since| since.elapsed() < pace.patience)
    }

    fn end(&mut self, found: io::Result<Disk>, pace: Pace) {
        let took = self.looking_since.take().map(|since| since.elapsed()).unwrap_or_default();
        self.ended = self.begun;
        match found {
            Ok(disk) => {
                self.disk = disk;
                if !self.here || took >= pace.patience {
                    let away_for = self.found_at.elapsed();
                    tracing::info!(?away_for, "the directory of the originals is within reach again");
                }
                self.here = true;
                self.found_at = Instant::now();
            }
            Err(error) => {
                if self.here {
                    tracing::warn!(%error, "the directory of the originals is out of reach");
                    self.losses += 1;
                }
                self.here = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::{Away, Pace, Reach, is_away};
    use crate::error::Error;
    use crate::space::{Disk, Room};
    use crate::testing::until;

    const DISK: Disk = Disk { device: 1, room: Room { total: 100, free: 50 } };
    const PACE: Pace = Pace {
        check: Duration::from_millis(20),
        recheck: Duration::from_millis(20),
        slow: Duration::from_millis(100),
        patience: Duration::from_millis(600),
    };
    /// Looks only when it is asked to.
    const ASKED: Pace = Pace { check: Duration::from_secs(600), recheck: Duration::from_secs(600), ..PACE };

    /// A directory that is there while the switch is on.
    fn switched(pace: Pace) -> (Arc<AtomicBool>, Reach) {
        let there = Arc::new(AtomicBool::new(true));
        let look = Arc::clone(&there);
        let look = move || if look.load(Ordering::SeqCst) { Ok(DISK) } else { Err(io::ErrorKind::NotFound.into()) };
        (there, Reach::watch(DISK, look, pace).expect("watch"))
    }

    #[tokio::test]
    async fn originals_beside_the_database_are_always_within_reach() {
        let reach = Reach::default();

        assert!(reach.is_here());
        assert_eq!(reach.away_for(), None);
        let visit = reach.visit().await.expect("a visit");
        assert_eq!(reach.still(visit).await, Ok(()));
    }

    #[tokio::test]
    async fn notices_when_they_go_and_when_they_are_back() {
        let (there, reach) = switched(PACE);
        assert!(reach.visit().await.is_ok());

        there.store(false, Ordering::SeqCst);
        until(|| !reach.is_here()).await;
        assert!(matches!(reach.visit().await, Err(Away)));
        assert!(reach.away_for().is_some());
        assert_eq!(reach.disk(), None);

        there.store(true, Ordering::SeqCst);
        until(|| reach.is_here()).await;
        assert!(reach.visit().await.is_ok());
        assert_eq!((reach.away_for(), reach.disk()), (None, Some(DISK)));
    }

    #[tokio::test]
    async fn a_failure_is_theirs_only_when_they_are_away() {
        let (there, reach) = switched(ASKED);

        let own = reach.using(async { Err::<(), _>(io::Error::from(io::ErrorKind::InvalidData)) }).await;
        assert_eq!(own.expect_err("fails").kind(), io::ErrorKind::InvalidData);

        there.store(false, Ordering::SeqCst);
        let theirs = reach.using(async { Err::<(), _>(io::Error::from(io::ErrorKind::NotFound)) }).await;
        assert!(is_away(&theirs.expect_err("fails")));
    }

    #[tokio::test]
    async fn what_was_found_counts_only_if_they_were_there_all_along() {
        let (there, reach) = switched(PACE);
        assert_eq!(reach.judging(async { Ok::<_, Away>("missing") }).await, Ok("missing"));

        let gone_for_a_moment = async {
            there.store(false, Ordering::SeqCst);
            until(|| !reach.is_here()).await;
            there.store(true, Ordering::SeqCst);
            until(|| reach.is_here()).await;
            Ok::<_, Away>("missing")
        };

        assert_eq!(reach.judging(gone_for_a_moment).await, Err(Away));
    }

    #[tokio::test]
    async fn a_look_that_began_before_does_not_answer() {
        let (release, released) = mpsc::channel::<()>();
        let looks = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&looks);
        let look = move || {
            // The first look finds them, only just before they go.
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                released.recv().map_err(io::Error::other)?;
                return Ok(DISK);
            }
            Err(io::ErrorKind::NotFound.into())
        };
        let reach = Reach::watch(DISK, look, Pace { check: Duration::from_millis(1), slow: PACE.patience, ..PACE })
            .expect("watch");
        until(|| looks.load(Ordering::SeqCst) == 1).await;
        let visit = reach.visit().await.expect("a visit");

        let (still, ()) = tokio::join!(reach.still(visit), async { release.send(()).expect("a look waits") });

        assert_eq!(still, Err(Away));
    }

    #[tokio::test]
    async fn one_that_does_not_answer_is_waited_for_and_then_given_up() {
        let (answer, answers) = mpsc::channel::<()>();
        let look = move || answers.recv().map(|()| DISK).map_err(io::Error::other);
        let reach = Reach::watch(DISK, look, PACE).expect("watch");
        until(|| reach.0.as_ref().is_some_and(|watched| watched.seen.borrow().looking_since.is_some())).await;
        tokio::time::sleep(PACE.slow).await;

        // Disks that slept answer after a while, and nobody was turned away.
        let (visit, ()) = tokio::join!(reach.visit(), async {
            tokio::time::sleep(PACE.slow).await;
            answer.send(()).expect("a look waits");
        });
        assert!(visit.is_ok());

        until(|| !reach.is_here()).await;
        let begun = Instant::now();
        assert!(matches!(reach.visit().await, Err(Away)));
        assert!(begun.elapsed() < PACE.slow, "nobody waits once they are away");

        answer.send(()).expect("a look waits");
        until(|| reach.is_here()).await;
    }

    #[tokio::test]
    async fn work_that_hangs_is_given_up_with_them() {
        let (there, reach) = switched(PACE);
        let hung = reach.using(std::future::pending::<Result<(), Away>>());

        let (done, ()) = tokio::join!(hung, async { there.store(false, Ordering::SeqCst) });

        assert_eq!(done, Err(Away));
    }

    #[tokio::test]
    async fn work_gives_up_on_a_look_without_an_answer() {
        let (_never, answers) = mpsc::channel::<()>();
        let look = move || answers.recv().map(|()| DISK).map_err(io::Error::other);
        let reach = Reach::watch(DISK, look, PACE).expect("watch");

        let begun = Instant::now();
        assert_eq!(reach.judging(std::future::pending::<Result<(), Away>>()).await, Err(Away));

        assert!(begun.elapsed() >= PACE.patience);
    }

    #[tokio::test]
    async fn what_is_kept_aside_is_dropped_by_another_thread() {
        struct Told(mpsc::Sender<std::thread::ThreadId>);
        impl Drop for Told {
            fn drop(&mut self) {
                let _ = self.0.send(std::thread::current().id());
            }
        }
        let (told, tells) = mpsc::channel();
        let here = std::thread::current().id();

        drop(Reach::default().aside(Told(told.clone())));
        assert_eq!(tells.recv(), Ok(here));

        let (_there, reach) = switched(PACE);
        drop(reach.aside(Told(told.clone())));
        let elsewhere = tokio::task::spawn_blocking(move || tells.recv()).await.expect("a thread").expect("dropped");
        assert_ne!(elsewhere, here);
    }

    #[test]
    fn an_error_tells_through_others_that_they_are_away() {
        assert!(is_away(&Away));
        assert!(is_away(&io::Error::from(Away)));
        assert!(is_away(&io::Error::other(io::Error::from(Away))));
        assert!(is_away(&Error::OriginalsAway));
        assert!(is_away(&Error::Internal(io::Error::from(Away).into())));
        assert!(!is_away(&io::Error::from(io::ErrorKind::NotFound)));
        assert!(!is_away(&Error::InsufficientStorage));
    }
}
