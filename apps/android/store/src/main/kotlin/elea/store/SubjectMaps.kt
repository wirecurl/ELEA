package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlin.time.Duration.Companion.minutes

/** Longer than the server takes, which may have others to look at before. */
private val LONGEST_SEARCH = 4.minutes

/**
 * Where the subject of a photo is, as a picture in grey that the server found. Its name in masks is its SHA-256. The
 * phone keeps what an edit needs, so that it can draw that without the server.
 */
public class SubjectMaps internal constructor(
    private val api: ApiClient,
    private val requests: Requests,
    private val database: Database,
) {
    /**
     * Has the server find the subject of the photo with this [key] and names the map of it; null when the photo has no
     * clear one. That takes from some seconds to minutes. The server goes on when this is cancelled, so asking again takes
     * up where it is. Fails with an [ApiException].
     */
    public suspend fun find(key: Long): String? {
        val id =
            withContext(Dispatchers.IO) { database.look { photoOf(it, key) } }
                ?: throw ApiException.Refused(404, ASSETS_NOT_FOUND, emptyList(), null, "the photo is gone")
        return requests.answered { api.ask<Found>("POST", "api/assets/$id/subject", LONGEST_SEARCH) }.map
    }

    /**
     * The map with this [sha256] of a subject in the photo with this [key]; null when there is none. One the phone does
     * not have is fetched, or is null as well without [fetch]. Fails with an [ApiException] when the server cannot be
     * asked.
     */
    public suspend fun map(
        key: Long,
        sha256: String,
        fetch: Boolean = true,
    ): ByteArray? {
        withContext(Dispatchers.IO) { database.look { readMap(it, sha256) } }?.let { return it }
        if (!fetch) return null
        val id = withContext(Dispatchers.IO) { database.look { photoOf(it, key) } } ?: return null
        val map = requests.answered { api.named(sha256, "api/assets/$id/subject/$sha256") } ?: return null
        withContext(Dispatchers.IO) { database.write { keepMap(it, sha256, map) } }
        return map
    }

    @Serializable
    private class Found(
        val map: String? = null,
    )
}

/**
 * The name of the map that the masks in some [settings] are of, in SQL; NULL without one. All of a photo are of the same.
 * Points of strokes are many, so only settings that mention a subject are gone through.
 */
internal fun mapIn(settings: String): String =
    """
    (
        SELECT atom FROM json_tree(iif(instr($settings, '"subject"') > 0, $settings, '{}'), '$.masks')
        WHERE key = 'map' AND path LIKE '%.subject' LIMIT 1
    )
    """

internal fun readMap(
    connection: SQLiteConnection,
    sha256: String,
): ByteArray? =
    connection.query("SELECT content FROM subject_maps WHERE sha256 = ?", sha256) { it.getBlob(0) }.firstOrNull()

internal fun keepMap(
    connection: SQLiteConnection,
    sha256: String,
    content: ByteArray,
): Unit = connection.run("INSERT OR IGNORE INTO subject_maps (sha256, content) VALUES (?, ?)", sha256, content)

/** Leaves only the maps that a photo the user does not hide needs for its edit, a waiting one or a version. */
internal fun dropMaps(connection: SQLiteConnection) {
    val edit = mapIn("e.settings")
    connection.run(
        """
        DELETE FROM subject_maps WHERE sha256 NOT IN (
            SELECT map FROM (
                SELECT $edit AS map, asset_id FROM edits e
                UNION ALL SELECT $edit, asset_id FROM change_edits e
                UNION ALL SELECT ${mapIn("v.settings")}, v.asset_id
                    FROM (
                        SELECT a.id AS asset_id, json_extract(value, '$.settings') AS settings
                        FROM assets a, json_each(a.versions) WHERE a.versions IS NOT NULL
                        UNION ALL SELECT c.asset_id, json_extract(value, '$.settings')
                        FROM change_versions c, json_each(c.namings)
                    ) v
            ) WHERE map IS NOT NULL AND asset_id IN (SELECT id FROM assets WHERE trashed <> $AS_HIDDEN)
        )
        """,
    )
}
