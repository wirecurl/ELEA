-- What the scrub found when it last read an original: when it read it, when its bytes last matched, and what is wrong.
CREATE TABLE blob_checks (
    sha256 TEXT PRIMARY KEY REFERENCES blobs (sha256) ON DELETE CASCADE,
    checked_at INTEGER NOT NULL,
    verified_at INTEGER,
    problem TEXT CHECK (problem IN ('missing', 'wrong_size', 'wrong_hash', 'unreadable'))
) STRICT, WITHOUT ROWID;
CREATE INDEX blob_checks_checked ON blob_checks (checked_at);
CREATE INDEX blob_checks_problem ON blob_checks (problem) WHERE problem IS NOT NULL;
