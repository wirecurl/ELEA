-- The kinds of job an admin paused. Those somebody waits for run all the same.
CREATE TABLE paused_jobs (
    kind TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;
-- The jobs page of administration counts them while it is open.
CREATE INDEX jobs_standing ON jobs (kind, state);
