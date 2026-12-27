-- What people took themselves, in the order they did, with all that looking for trips and telling of them asks of it.
CREATE INDEX assets_taken ON assets (library_id, contributor_id, captured_local, place_id, id)
    WHERE camera_photo = 1 AND guest_name IS NULL AND primary_resource_id IS NOT NULL AND trashed_at IS NULL
        AND archived = 0 AND captured_local IS NOT NULL;
