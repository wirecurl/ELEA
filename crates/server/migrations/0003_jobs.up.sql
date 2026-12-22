-- Background work that survives restarts. A finished job is deleted; one that ran out of attempts stays `failed`.
-- Lower `priority` runs first. `run_after` is when a queued job may run, in Unix seconds.
CREATE TABLE jobs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    payload TEXT NOT NULL,
    priority INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    run_after INTEGER NOT NULL,
    last_error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX jobs_next ON jobs (priority, run_after, id) WHERE state = 'queued';
-- The same work is queued at most once; a job that is already running may be queued again.
CREATE UNIQUE INDEX jobs_queued_once ON jobs (kind, payload) WHERE state = 'queued';
CREATE INDEX jobs_work ON jobs (kind, payload);
