-- How many assets the account had when the run started, whether an admin asked the running run to stop, and whether
-- the last run ended that way.
ALTER TABLE immich_sources ADD COLUMN run_total INTEGER CHECK (run_total >= 0);
ALTER TABLE immich_sources ADD COLUMN stop_requested INTEGER NOT NULL DEFAULT 0 CHECK (stop_requested IN (0, 1));
ALTER TABLE immich_sources ADD COLUMN run_stopped INTEGER NOT NULL DEFAULT 0 CHECK (run_stopped IN (0, 1));
