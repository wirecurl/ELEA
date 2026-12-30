package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.execSQL

/** What a page may have changed of what is shown. */
internal data class Changed(
    val library: Boolean,
    /** Who the people are and which faces are theirs. What changed of the library may change them, too. */
    val people: Boolean,
    /** Faces are gone, and with them the right to keep their pictures. */
    val removedFaces: Boolean,
    /** Assets are gone, of which the user may hide some, so that the phone must keep no picture of them. */
    val removedAssets: Boolean,
    /** Albums were counted by a list the sync has outrun. */
    val isListOutrun: Boolean = false,
)

/** The store as the mirror of what the server sends, a page at a time. */
internal class Mirror(
    private val database: Database,
) {
    /** Where the next page starts; from the beginning without one. */
    fun cursor(): String? =
        database.look { it.query("SELECT cursor FROM sync_state") { row -> row.textOrNull(0) }.single() }

    /** Whether everything the server has arrived at least once. */
    fun isComplete(): Boolean =
        database.look { it.query("SELECT complete FROM sync_state") { row -> row.getLong(0) }.single() == 1L }

    /** Starts over from the first page. What the store holds stays until the last page shows what is gone. */
    fun beginResync() =
        database.write {
            it.execSQL("UPDATE sync_state SET cursor = NULL, resyncing = 1, generation = generation + 1")
        }

    /** Whether there are assets a resync would tell more of, if the server does, and none is under way. */
    fun lacksTraits(): Boolean {
        val lacks = "NOT resyncing AND EXISTS (SELECT 1 FROM assets WHERE traits IS NULL)"
        return database.look { it.query("SELECT $lacks FROM sync_state") { row -> row.getLong(0) }.single() == 1L }
    }

    /** Keeps whether the server [tells] what the store lacks for collections and says whether that is news. */
    fun keepTellsCollections(tells: Boolean): Boolean =
        database.write {
            it
                .query(
                    "UPDATE sync_state SET tells_collections = ? WHERE tells_collections IS NOT ?1 RETURNING 1",
                    tells,
                ) {}
                .isNotEmpty()
        }

    /**
     * Applies a page of sync number [sync] in one transaction: what disappeared, then its rows with the queued changes
     * on top, then its cursor. After the last page, changes the server had when the sync began are no longer needed as
     * far as it or the [readings] of albums, by their ids, brought them.
     */
    fun apply(
        page: SyncPage,
        sync: Long,
        readings: Map<String, Long> = emptyMap(),
    ): Changed =
        database.write { connection ->
            val (generation, trashDays) =
                connection
                    .query("SELECT generation, trash_days FROM sync_state") { it.getLong(0) to it.intOrNull(1) }
                    .single()
            // An asset that moved left one library and is in the other: it is still the same one here.
            val arrived = page.assets.mapTo(HashSet()) { it.id }
            page.tombstones.filterNot { it.kind == "asset" && it.id in arrived }.forEach { bury(connection, it) }
            Rows(connection, generation).use { it.put(page) }
            connection.run("UPDATE sync_state SET cursor = ?, trash_days = ?", page.cursor, page.trashDays)
            if (page.assets.any { it.traits.document != null }) {
                connection.execSQL("UPDATE sync_state SET tells_contents = 1")
            }
            if (page.assets.any { it.keywords != null }) {
                connection.execSQL("UPDATE sync_state SET tells_labels = 1")
            }
            val removed = !page.hasMore && finish(connection)
            if (removed || page.tombstones.isNotEmpty()) findAssets(connection)
            val settled = if (page.hasMore) emptyList() else forgetSent(connection, sync, readings)
            val recounted = page.seq?.takeIf { !page.hasMore }?.let { countOthers(connection, it) }
            if (removed || page.libraries.isNotEmpty() || page.tombstones.any { it.kind == "library" }) {
                applyMoves(connection)
            }
            Changed(
                library =
                    page.changesLibrary || removed || recounted?.changed == true || settled.any { !it.isOfPeople } ||
                        page.trashDays != trashDays,
                people = page.changesPeople || settled.any { it.isOfPeople },
                removedFaces = page.removesFaces || removed,
                removedAssets = removed || page.tombstones.any { it.kind == "asset" || it.kind == "library" },
                isListOutrun = recounted?.isOutrun == true,
            )
        }

    private fun bury(
        connection: SQLiteConnection,
        gone: SyncPage.Tombstone,
    ) {
        when (gone.kind) {
            "library" -> {
                connection.run(
                    "DELETE FROM album_assets WHERE asset_id IN (SELECT id FROM assets WHERE server_library_id = ?)",
                    gone.id,
                )
                buryFaces(connection, gone.id)
                connection.run("DELETE FROM people WHERE library_id = ?", gone.id)
                connection.deleteAssets("server_library_id = ?", gone.id)
                connection.run("DELETE FROM stacks WHERE library_id = ?", gone.id)
                connection.run("DELETE FROM libraries WHERE id = ?", gone.id)
            }

            "asset" -> {
                connection.run("DELETE FROM album_assets WHERE asset_id = ?", gone.id)
                connection.run("DELETE FROM faces WHERE asset_id = ?", gone.id)
                connection.deleteAssets("id = ?", gone.id)
            }

            "stack" -> {
                connection.run("UPDATE assets SET stack_id = NULL WHERE stack_id = ?", gone.id)
                connection.run("DELETE FROM stacks WHERE id = ?", gone.id)
            }

            "album" -> {
                connection.run("DELETE FROM album_assets WHERE album_id = ?", gone.id)
                connection.run("DELETE FROM albums WHERE id = ?", gone.id)
            }

            "albumAsset" -> {
                connection.run(
                    "DELETE FROM album_assets WHERE album_id = ? AND asset_id = ?",
                    gone.albumId,
                    gone.assetId,
                )
            }

            "person" -> {
                connection.run("DELETE FROM people WHERE id = ?", gone.id)
            }

            "face" -> {
                // One that was taken away and is wanted back comes back once the server has heard of that.
                connection.run(
                    """
                    UPDATE faces SET generation = $ONLY_HERE
                    WHERE id = ?1 AND id IN (SELECT face_id FROM change_places) AND NOT ${isGone("?1")}
                    """,
                    gone.id,
                )
                connection.run("DELETE FROM faces WHERE id = ? AND generation <> $ONLY_HERE", gone.id)
            }

            "libraryFaces" -> {
                buryFaces(connection, gone.id)
            }
        }
    }

    private fun buryFaces(
        connection: SQLiteConnection,
        library: String?,
    ) = connection.run(
        "DELETE FROM faces WHERE asset_id IN (SELECT id FROM assets WHERE server_library_id = ?)",
        library,
    )

    /** After the last page, a resync removes what its pages did not bring; says whether there was one. */
    private fun finish(connection: SQLiteConnection): Boolean {
        val resyncing = connection.query("SELECT resyncing FROM sync_state") { it.getLong(0) }.single() == 1L
        if (resyncing) {
            val left = "generation < (SELECT generation FROM sync_state) AND generation <> $ONLY_HERE"
            connection.deleteAssets(left)
            listOf("users", "libraries", "stacks", "albums", "album_assets", "people", "faces").forEach {
                connection.execSQL("DELETE FROM $it WHERE $left")
            }
        }
        connection.execSQL("UPDATE sync_state SET resyncing = 0, complete = 1")
        return resyncing
    }
}

/** The state of an edit whose picture the server shows. */
internal const val READY = "ready"

private val PAIRED_VIDEOS = setOf(Role.PAIRED_VIDEO.text, Role.FULL_SIZE_PAIRED_VIDEO.text)
private val PHOTOS = setOf(Role.PHOTO.text, Role.ALTERNATE_PHOTO.text)

/** The bits of [Trait]; null from a server that does not know them yet. */
private fun traitsOf(asset: SyncPage.Asset): Int? {
    val isTaken = asset.takenByContributor ?: return null
    return listOf(
        Trait.TAKEN_BY_CONTRIBUTOR to isTaken,
        Trait.SELFIE to asset.traits.selfie,
        Trait.PANORAMA to asset.traits.panorama,
        Trait.SCREENSHOT to asset.traits.screenshot,
        Trait.DOCUMENT to (asset.traits.document == true),
        Trait.RECEIPT to asset.traits.receipt,
        Trait.HANDWRITING to asset.traits.handwriting,
        Trait.ILLUSTRATION to asset.traits.illustration,
        Trait.QR_CODE to asset.traits.qrCode,
    ).sumOf { (bit, has) -> if (has) bit else 0 }
}

/** How long the whole of it is, also when it shows only a part. */
private fun wholeMsOf(asset: SyncPage.Asset): Long? =
    if (asset.trim == null) {
        asset.durationMs
    } else {
        listOf(Role.FULL_SIZE_VIDEO, Role.VIDEO).firstNotNullOfOrNull { role ->
            asset.resources
                .filter { it.role == role.text }
                .maxByOrNull { it.id }
                ?.durationMs
        }
    }

/** Writes the rows of a page, each replacing what the store has under its id. */
private class Rows(
    private val connection: SQLiteConnection,
    private val generation: Long,
) : AutoCloseable {
    private val asset =
        connection.prepare(
            """
            INSERT INTO assets (key, id, library_id, contributor_id, is_video, taken_at, offset_seconds, capture_source,
                created_at, width, height, duration_ms, caption, display, thumbhash, stack_id, primary_resource_id,
                place_id, city, region, country_code, latitude, longitude, server_library_id, server_favourite,
                server_archived, server_trashed, trashed_at, trashed_by, live, raw, server_traits, server_rating,
                server_keywords, whole_ms, versions, generation)
            VALUES (?1, ?2, ?3, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?3, ?, ?, ?, ?, ?, ?, ?, ?, ?,
                ?, ?, ?, ?)
            ON CONFLICT (id) DO UPDATE SET library_id = excluded.library_id, contributor_id = excluded.contributor_id,
                is_video = excluded.is_video, taken_at = excluded.taken_at, offset_seconds = excluded.offset_seconds,
                capture_source = excluded.capture_source, created_at = excluded.created_at, width = excluded.width,
                height = excluded.height, duration_ms = excluded.duration_ms, caption = excluded.caption,
                display = excluded.display, thumbhash = excluded.thumbhash, stack_id = excluded.stack_id,
                primary_resource_id = excluded.primary_resource_id, place_id = excluded.place_id,
                city = excluded.city, region = excluded.region, country_code = excluded.country_code,
                latitude = excluded.latitude, longitude = excluded.longitude,
                server_library_id = excluded.server_library_id,
                server_favourite = excluded.server_favourite, server_archived = excluded.server_archived,
                server_trashed = excluded.server_trashed, trashed_at = excluded.trashed_at,
                trashed_by = excluded.trashed_by, live = excluded.live, raw = excluded.raw,
                server_traits = excluded.server_traits, server_rating = excluded.server_rating,
                server_keywords = excluded.server_keywords, whole_ms = excluded.whole_ms,
                versions = excluded.versions, generation = excluded.generation
            RETURNING key
            """,
        )
    private val phone = PhoneLinks(connection)
    private val overlay = Overlay(connection)
    private val places = PlaceOverlay(connection)
    private val german = GermanPlaces(connection)
    private val noResources = connection.prepare("DELETE FROM resources WHERE asset_key = ?")

    // A file moves to another asset when two are merged; the asset that had it may come later.
    private val resource =
        connection.prepare(
            """
            INSERT OR REPLACE INTO resources (id, asset_key, role, sha256, size, camera_raw, mime_type,
                original_filename, width, height)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
        )

    private val face =
        connection.prepare(
            """
            INSERT INTO faces (id, asset_id, server_person_id, person_id, "left", top, width, height, generation)
            VALUES (?1, ?2, ?3, ${personOfFace("?1", "?3")}, ?, ?, ?, ?, ?)
            ON CONFLICT (id) DO UPDATE SET asset_id = excluded.asset_id, server_person_id = excluded.server_person_id,
                person_id = excluded.person_id, "left" = excluded."left", top = excluded.top, width = excluded.width,
                height = excluded.height, generation = excluded.generation
            """,
        )

    private val edit =
        connection.prepare(
            """
            INSERT INTO edits (asset_id, settings, state, rendering_id, geometry_id, rendered, untouched_file,
                untouched_thumbhash, own_edit_at)
            VALUES (?1, ?2, ?3, ?4, ?5, iif(?3 = '$READY', ?2, NULL), ?6, ?7, ?8)
            ON CONFLICT (asset_id) DO UPDATE SET settings = excluded.settings, state = excluded.state,
                rendering_id = excluded.rendering_id, geometry_id = excluded.geometry_id,
                rendered = iif(excluded.state <> '$READY' AND excluded.rendering_id IS edits.rendering_id,
                    edits.rendered, excluded.rendered),
                untouched_file = ifnull(excluded.untouched_file, edits.untouched_file),
                untouched_thumbhash = ifnull(excluded.untouched_thumbhash, edits.untouched_thumbhash),
                own_edit_at = excluded.own_edit_at
            """,
        )
    private val noEdit = connection.prepare("DELETE FROM edits WHERE asset_id = ?")
    private val trim = connection.prepare("INSERT OR REPLACE INTO trims VALUES (?, ?, ?, ?, ?, ?)")
    private val noTrim = connection.prepare("DELETE FROM trims WHERE asset_id = ?")

    fun put(page: SyncPage) {
        page.users.forEach {
            connection.run(
                """
                INSERT INTO users (id, name, generation) VALUES (?, ?, ?)
                ON CONFLICT (id) DO UPDATE SET name = excluded.name, generation = excluded.generation
                """,
                it.id,
                it.name,
                generation,
            )
        }
        page.libraries.forEach(::put)
        page.stacks.forEach {
            connection.run(
                """
                INSERT INTO stacks (id, library_id, kind, key_asset_id, generation) VALUES (?, ?, ?, ?, ?)
                ON CONFLICT (id) DO UPDATE SET library_id = excluded.library_id, kind = excluded.kind,
                    key_asset_id = excluded.key_asset_id, generation = excluded.generation
                """,
                it.id,
                it.libraryId,
                it.kind,
                it.keyAssetId,
                generation,
            )
        }
        page.assets.forEach(::put)
        page.albums.forEach {
            connection.run(
                """
                INSERT INTO albums (id, name, created_at, generation) VALUES (?, ?, ?, ?)
                ON CONFLICT (id) DO UPDATE SET name = excluded.name, created_at = excluded.created_at,
                    generation = excluded.generation
                """,
                it.id,
                it.name,
                it.createdAt,
                generation,
            )
        }
        page.albumAssets.forEach {
            connection.run(
                """
                INSERT INTO album_assets (album_id, asset_id, added_at, generation) VALUES (?, ?, ?, ?)
                ON CONFLICT (album_id, asset_id) DO UPDATE SET added_at = excluded.added_at,
                    generation = excluded.generation
                """,
                it.albumId,
                it.assetId,
                it.addedAt,
                generation,
            )
        }
        page.people.forEach {
            connection.run(
                """
                INSERT INTO people (id, library_id, name, hidden, cover_face_id, generation) VALUES (?, ?, ?, ?, ?, ?)
                ON CONFLICT (id) DO UPDATE SET library_id = excluded.library_id, name = excluded.name,
                    hidden = excluded.hidden, cover_face_id = excluded.cover_face_id, generation = excluded.generation
                """,
                it.id,
                it.libraryId,
                it.name,
                it.hidden,
                it.coverFaceId,
                generation,
            )
        }
        page.faces.forEach {
            face.again(it.id, it.assetId, it.personId, it.left, it.top, it.width, it.height, generation)
            places.arrived(it.id)
        }
    }

    private fun put(library: SyncPage.Library) {
        connection.run(
            """
            INSERT INTO libraries (id, kind, name, generation) VALUES (?, ?, ?, ?)
            ON CONFLICT (id) DO UPDATE SET kind = excluded.kind, name = excluded.name,
                generation = excluded.generation
            """,
            library.id,
            library.kind,
            library.name,
            generation,
        )
        connection.run("DELETE FROM library_members WHERE library_id = ?", library.id)
        library.members.forEachIndexed { position, member ->
            connection.run("INSERT INTO library_members VALUES (?, ?, ?)", library.id, position, member.id)
        }
    }

    private fun put(row: SyncPage.Asset) {
        val before = if (row.edit?.rendering == null) null else readUntouched(connection, row.id)
        asset.again(
            phone.keyFor(row),
            row.id,
            row.libraryId,
            row.contributorId,
            row.kind == "video",
            // Placed by the wall clock where it was taken; without a capture time by when it arrived, in UTC.
            row.capture?.local ?: row.createdAt,
            row.capture?.offsetSeconds,
            row.capture?.source,
            row.createdAt,
            row.width,
            row.height,
            row.durationMs,
            row.caption,
            row.display,
            row.thumbhash,
            row.stackId,
            row.primaryResourceId,
            row.place?.id,
            row.place?.city,
            row.place?.region,
            row.place?.countryCode,
            row.place?.latitude,
            row.place?.longitude,
            row.favourite,
            row.archived,
            row.trashedAt != null,
            row.trashedAt,
            row.trashedBy,
            row.livePhoto ?: (row.kind == "image" && row.resources.any { it.role in PAIRED_VIDEOS }),
            row.resources.any { it.cameraRaw && it.role in PHOTOS },
            traitsOf(row),
            row.rating,
            textOf(row.keywords.orEmpty()),
            wholeMsOf(row),
            versionsOf(row),
            generation,
        )
        val key = asset.getLong(0)
        asset.reset()
        row.place?.let { german.put(it.id, it.de) }
        row.edit.let {
            if (it == null) {
                noEdit.again(row.id)
            } else {
                val settings = EditSettings.textOf(it.settings, it.style)
                edit.again(
                    row.id,
                    settings,
                    it.state,
                    it.rendering?.id,
                    it.rendering?.geometryId,
                    before?.file,
                    before?.thumbhash,
                    row.ownEditAt,
                )
            }
        }
        row.trim.let {
            if (it == null) {
                noTrim.again(row.id)
            } else {
                trim.again(row.id, it.startMs, it.endMs, it.state, it.renderingId, it.downloadDelayMs)
            }
        }
        noResources.again(key)
        row.resources.forEach {
            resource.again(
                it.id,
                key,
                it.role,
                it.sha256,
                it.size,
                it.cameraRaw,
                it.mimeType,
                it.originalFilename,
                it.width,
                it.height,
            )
        }
        overlay.arrived(row.id, isEdited = row.edit != null)
        phone.link(key, row)
    }

    override fun close() =
        listOf(asset, phone, overlay, noResources, resource, face, places, german, edit, noEdit, trim, noTrim)
            .forEach { it.close() }
}
