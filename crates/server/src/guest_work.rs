//! What is being made for guests of album links. A link can be passed on to anybody, so only so much waits for it.

use std::sync::{Mutex, PoisonError};

use rusqlite::Connection;
use uuid::Uuid;

use crate::db::jobs::Status;
use crate::error::Error;
use crate::jobs::{self, Job};

/// How many files are made for the guests of one link at a time.
const PER_LINK: usize = 8;
/// How many for those of all links together.
const IN_ALL: usize = 64;

/// The link by which each file was asked for first. A server that starts anew counts from the beginning.
#[derive(Debug, Default)]
pub struct GuestWork(Mutex<Vec<(Uuid, Job)>>);

impl GuestWork {
    /// Notes that `job` will be queued for a guest of `link`, unless too many are not done yet. Call it in the
    /// transaction that queues the job.
    pub fn admit(&self, conn: &Connection, link: Uuid, job: &Job) -> Result<(), Error> {
        let mut noted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut open = Vec::with_capacity(noted.len() + 1);
        for (link, job) in noted.drain(..) {
            if matches!(jobs::status(conn, &job)?, Status::Queued { .. } | Status::Running) {
                open.push((link, job));
            }
        }
        *noted = open;
        if noted.len() >= IN_ALL || noted.iter().filter(|(by, _)| *by == link).count() >= PER_LINK {
            return Err(Error::TooManyFiles);
        }
        noted.push((link, job.clone()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{IN_ALL, PER_LINK};
    use crate::error::Error;
    use crate::jobs::{BarePhoto, Job, Priority, enqueue};
    use crate::testing::TestApp;

    /// How many new files `link` may have made until it is refused, up to `most`.
    async fn admitted(app: &TestApp, link: Uuid, most: usize) -> usize {
        let state = app.state().clone();
        app.store()
            .write(move |tx| {
                for count in 0..most {
                    let job = Job::BarePhoto(BarePhoto { asset: Uuid::now_v7() });
                    match state.guest_work().admit(tx, link, &job) {
                        Ok(()) => enqueue(tx, &job, Priority::Arrived)?,
                        Err(Error::TooManyFiles) => return Ok(count),
                        Err(error) => return Err(error),
                    }
                }
                Ok(most)
            })
            .await
            .expect("admitted")
    }

    #[tokio::test]
    async fn only_so_much_is_made_for_a_link_and_for_all_of_them() {
        let app = TestApp::new();
        let link = Uuid::now_v7();
        assert_eq!(admitted(&app, link, 100).await, PER_LINK);
        app.sql("DELETE FROM jobs WHERE id IN (SELECT id FROM jobs LIMIT 1)", []).await;
        app.sql("UPDATE jobs SET state = 'failed' WHERE id IN (SELECT id FROM jobs LIMIT 1)", []).await;
        app.sql(
            "UPDATE jobs SET state = 'running' WHERE id IN (SELECT id FROM jobs WHERE state = 'queued' LIMIT 1)",
            [],
        )
        .await;
        assert_eq!(admitted(&app, link, 100).await, 2, "one that is made and one that failed for good make room");

        let mut all = PER_LINK;
        while all < IN_ALL {
            all += admitted(&app, Uuid::now_v7(), PER_LINK).await;
        }
        assert_eq!(all, IN_ALL);
        assert_eq!(admitted(&app, Uuid::now_v7(), 1).await, 0, "a new link has to wait too");
    }
}
