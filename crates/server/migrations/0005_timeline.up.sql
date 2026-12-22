-- The timeline reads a library's assets by month of `coalesce(captured_local, created_at)`.
CREATE INDEX assets_timeline ON assets (library_id, coalesce(captured_local, created_at));
