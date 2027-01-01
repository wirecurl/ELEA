//! The jobs as administration sees them: kinds that belong together are one queue, which an admin can look at, run,
//! pause and have try again.

use elea_protocol::{JobAction, JobFailure, JobObstacle, JobQueue, JobQueueName};
use rusqlite::Connection;
use time::OffsetDateTime;

use super::{CUT_VIDEO, DRAW_COPY, Job, Priority, TRANSCODE, enqueue, without_originals, without_space};
use crate::db;
use crate::error::Error;
use crate::schedules::Scheduled;
use crate::state::AppState;

/// The kinds that are queued long before they are due.
const TIMED: [&str; 1] = ["expire_upload"];

struct Queue {
    name: JobQueueName,
    kinds: &'static [&'static str],
    /// Those that wait while the queue is paused. Downloads of models do not, since an admin asks for them.
    pausable: &'static [&'static str],
    /// What finds the work there is to do. Empty where it only comes from elsewhere, or has a page that starts it.
    starts: &'static [Job],
    /// What of it starts once a day.
    schedule: Option<Scheduled>,
}

const QUEUES: [Queue; 16] = [
    Queue {
        name: JobQueueName::Pictures,
        kinds: &["derive", "preview_resource", "draw_unedited", "draw_light", "draw_edit", "find_raws_to_redraw"],
        pausable: &[],
        starts: &[],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Videos,
        kinds: &[TRANSCODE, CUT_VIDEO, "find_heavy_videos"],
        pausable: &[TRANSCODE, "find_heavy_videos"],
        starts: &[Job::FindHeavyVideos],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Imports,
        kinds: &["immich_import", "import"],
        pausable: &[],
        starts: &[],
        schedule: Some(Scheduled::Immich),
    },
    Queue {
        name: JobQueueName::Folder,
        kinds: &["folder_import"],
        pausable: &["folder_import"],
        starts: &[Job::FolderImport],
        schedule: Some(Scheduled::Folder),
    },
    Queue {
        name: JobQueueName::Search,
        kinds: &["download_models", "embed", "sort_contents"],
        pausable: &["embed", "sort_contents"],
        starts: &[Job::Embed, Job::SortContents],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Faces,
        kinds: &["download_face_models", "find_faces", "group_faces", "remove_face_images"],
        pausable: &["find_faces", "group_faces"],
        starts: &[Job::FindFaces, Job::GroupFaces],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Text,
        kinds: &["download_text_models", "read_texts"],
        pausable: &["read_texts"],
        starts: &[Job::ReadTexts],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Subjects,
        kinds: &["download_subject_model", "download_sky_models"],
        pausable: &[],
        starts: &[],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Duplicates,
        kinds: &["find_duplicates"],
        pausable: &["find_duplicates"],
        starts: &[Job::FindDuplicates],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Places,
        kinds: &["find_places", "find_trips"],
        pausable: &["find_places", "find_trips"],
        starts: &[Job::FindPlaces, Job::FindTrips],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Metadata,
        kinds: &["find_clips", "find_traits", "read_labels", "read_codes"],
        pausable: &["find_clips", "find_traits", "read_labels", "read_codes"],
        starts: &[Job::FindClips, Job::FindTraits, Job::ReadLabels, Job::ReadCodes],
        schedule: None,
    },
    Queue {
        name: JobQueueName::Copies,
        kinds: &[DRAW_COPY, "copy_part", super::BARE_VIDEO, super::BARE_PHOTO],
        pausable: &[],
        starts: &[],
        schedule: None,
    },
    Queue { name: JobQueueName::Guests, kinds: &["check_guest_files"], pausable: &[], starts: &[], schedule: None },
    Queue {
        name: JobQueueName::Snapshots,
        kinds: &["snapshot", "copy_snapshots"],
        pausable: &[],
        starts: &[],
        schedule: Some(Scheduled::Snapshots),
    },
    Queue {
        name: JobQueueName::Integrity,
        kinds: &["scrub"],
        pausable: &["scrub"],
        starts: &[Job::Scrub],
        schedule: Some(Scheduled::Integrity),
    },
    Queue {
        name: JobQueueName::Maintenance,
        kinds: &["prune", "tidy_imports", "purge_trash", "remove_files", "tidy_guests", "expire_upload"],
        pausable: &[],
        starts: &[Job::Prune, Job::TidyImports, Job::PurgeTrash, Job::RemoveFiles, Job::TidyGuests],
        schedule: None,
    },
];

impl Queue {
    fn named(name: JobQueueName) -> Result<&'static Self, Error> {
        QUEUES.iter().find(|queue| queue.name == name).ok_or_else(|| Error::internal("a queue without a definition"))
    }

    fn is_enabled(&self, conn: &Connection) -> rusqlite::Result<bool> {
        match self.name {
            JobQueueName::Search => db::settings::smart_search_enabled(conn),
            JobQueueName::Faces => db::settings::faces_enabled(conn),
            JobQueueName::Text => db::settings::text_recognition_enabled(conn),
            JobQueueName::Subjects => db::settings::subjects_enabled(conn),
            JobQueueName::Snapshots => Scheduled::Snapshots.is_enabled(conn),
            JobQueueName::Folder => Scheduled::Folder.is_enabled(conn),
            _ => Ok(true),
        }
    }

    /// Imports are started again on their own pages, where one that was stopped is not taken for one that failed.
    fn is_retried(&self) -> bool {
        self.name != JobQueueName::Imports
    }

    fn actions(&self, is_enabled: bool, is_paused: bool, has_failed: bool) -> Vec<JobAction> {
        let run = (!self.starts.is_empty() && is_enabled && !is_paused).then_some(JobAction::Run);
        let pause = (!self.pausable.is_empty()).then_some(if is_paused { JobAction::Resume } else { JobAction::Pause });
        let retry = (has_failed && self.is_retried()).then_some(JobAction::Retry);
        [run, pause, retry].into_iter().flatten().collect()
    }
}

/// Every queue and how it stands.
pub async fn describe(state: &AppState) -> Result<Vec<JobQueue>, Error> {
    let (no_space, no_originals) = (without_space(state).await, without_originals(state));
    let default = state.config().nightly_at;
    state
        .store()
        .read(move |conn| {
            let standings = db::jobs::standings(conn, &TIMED, db::now())?;
            let paused = db::jobs::paused(conn)?;
            QUEUES
                .iter()
                .map(|queue| {
                    let own = || standings.iter().filter(|standing| queue.kinds.contains(&standing.kind.as_str()));
                    let waits_for = |kinds: &[&str]| {
                        own().any(|standing| standing.queued > 0 && kinds.contains(&standing.kind.as_str()))
                    };
                    let last_failure = own()
                        .filter_map(|standing| standing.last_failure.as_ref())
                        .max_by_key(|(_, at)| *at)
                        .map(|(message, at)| {
                            let failed_at = OffsetDateTime::from_unix_timestamp(*at).map_err(Error::internal)?;
                            Ok::<_, Error>(JobFailure { message: message.clone(), failed_at })
                        })
                        .transpose()?;
                    let failed = own().map(|standing| standing.failed).sum();
                    let enabled = queue.is_enabled(conn)?;
                    let is_paused = queue.pausable.iter().any(|kind| paused.contains(*kind));
                    Ok(JobQueue {
                        name: queue.name,
                        enabled,
                        paused: is_paused,
                        running: own().map(|standing| standing.running).sum(),
                        waiting: own().map(|standing| standing.queued).sum(),
                        failed,
                        last_failure,
                        obstacle: if waits_for(no_originals) {
                            Some(JobObstacle::Originals)
                        } else if waits_for(&no_space) {
                            Some(JobObstacle::Space)
                        } else {
                            None
                        },
                        actions: queue.actions(enabled, is_paused, failed > 0),
                        schedule: queue.schedule.map(|scheduled| scheduled.describe(conn, default)).transpose()?,
                    })
                })
                .collect()
        })
        .await
}

/// Queues what the queue has to do now. Call [`AppState::jobs_queued`] once it is committed.
pub fn run(conn: &Connection, name: JobQueueName) -> Result<(), Error> {
    let queue = Queue::named(name)?;
    if queue.starts.is_empty() {
        return Err(Error::conflict("jobs_not_startable", "these jobs are not started here"));
    }
    if !queue.is_enabled(conn)? {
        return Err(Error::conflict("jobs_disabled", "what these jobs work for is turned off"));
    }
    let paused = db::jobs::paused(conn)?;
    if queue.pausable.iter().any(|kind| paused.contains(*kind)) {
        return Err(Error::conflict("jobs_paused", "these jobs are paused"));
    }
    queue.starts.iter().try_for_each(|job| enqueue(conn, job, Priority::Backlog))
}

/// Pauses the queue or lets it go on. What runs already finishes, and what a member waits for goes on. Call
/// [`AppState::jobs_queued`] once it is committed.
pub fn set_paused(conn: &Connection, name: JobQueueName, paused: bool) -> Result<(), Error> {
    let queue = Queue::named(name)?;
    if queue.pausable.is_empty() {
        return Err(Error::conflict("jobs_not_pausable", "these jobs cannot be paused"));
    }
    if paused {
        db::jobs::pause(conn, queue.pausable)?;
    } else {
        db::jobs::resume(conn, queue.pausable)?;
    }
    Ok(())
}

/// What of the queue starts once a day.
pub fn scheduled(name: JobQueueName) -> Result<Scheduled, Error> {
    Queue::named(name)?
        .schedule
        .ok_or_else(|| Error::conflict("jobs_not_scheduled", "these jobs start whenever there is something to do"))
}

/// Queues the jobs that ran out of attempts again. Call [`AppState::jobs_queued`] once it is committed.
pub fn retry(conn: &Connection, name: JobQueueName) -> Result<(), Error> {
    let queue = Queue::named(name)?;
    if !queue.is_retried() {
        return Err(Error::conflict("jobs_not_startable", "these jobs are not started here"));
    }
    Ok(db::jobs::retry_failed(conn, queue.kinds, db::now())?)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{QUEUES, TIMED};
    use crate::jobs::{CATCHING_UP, DERIVED_KINDS, Job, MAINTENANCE, NEEDING_ORIGINALS, ORIGINAL_KINDS};

    #[test]
    fn every_kind_is_in_one_queue() {
        let listed: Vec<&str> = QUEUES.iter().flat_map(|queue| queue.kinds).copied().collect();
        let distinct: HashSet<&str> = listed.iter().copied().collect();
        assert_eq!(listed.len(), distinct.len(), "a kind is in two queues");
        for kind in &listed {
            let error = Job::parse(kind, "null").expect_err("every payload is an object").to_string();
            assert!(!error.contains("unknown"), "{error}");
        }
        let known = DERIVED_KINDS
            .iter()
            .chain(&ORIGINAL_KINDS)
            .chain(&NEEDING_ORIGINALS)
            .chain(&TIMED)
            .copied()
            .chain(MAINTENANCE.iter().chain(&CATCHING_UP).map(Job::kind));
        for kind in known {
            assert!(distinct.contains(kind), "{kind} is in no queue");
        }
    }

    #[test]
    fn a_queue_pauses_and_starts_only_its_own() {
        let names: HashSet<String> = QUEUES.iter().map(|queue| format!("{:?}", queue.name)).collect();
        assert_eq!(names.len(), QUEUES.len());
        for queue in &QUEUES {
            assert!(queue.pausable.iter().all(|kind| queue.kinds.contains(kind)), "{:?}", queue.name);
            assert!(queue.starts.iter().all(|job| queue.kinds.contains(&job.kind())), "{:?}", queue.name);
        }
    }
}
