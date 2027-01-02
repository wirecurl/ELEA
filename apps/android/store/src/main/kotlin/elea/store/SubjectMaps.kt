package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.ApiClient
import elea.core.ApiException
import elea.core.PhotoPerson
import elea.core.SubjectKind
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlin.time.Duration.Companion.minutes

/** Longer than the server takes, which may have others to look at before. */
private val LONGEST_SEARCH = 4.minutes

/**
 * Where the subject of a photo, its sky or one of its persons is, as a picture in grey that the server found. Its name
 * in masks is its SHA-256. The phone keeps what an edit needs, so that it can draw that without the server.
 */
public class SubjectMaps internal constructor(
    private val api: ApiClient,
    private val requests: Requests,
    private val database: Database,
) {
    /**
     * Has the server find what is of this [kind] in the photo with this [key] and names the map of it; null when the
     * photo has no clear one. That takes from some seconds to minutes. Cancelling this does not stop what the server has
     * begun, which it keeps for the next time. Of persons there may be several, whom [findPersons] finds. Fails with an
     * [ApiException].
     */
    public suspend fun find(
        key: Long,
        kind: SubjectKind = SubjectKind.SUBJECT,
    ): String? {
        require(kind != SubjectKind.PERSON && kind != SubjectKind.EVERYONE) { "persons are found all at once" }
        val path = "api/assets/${idOf(key)}/subject"
        // A server that finds only subjects knows no kinds.
        val query = if (kind == SubjectKind.SKY) mapOf("kind" to "sky") else emptyMap()
        return requests.answered { api.ask<Found>("POST", path, LONGEST_SEARCH, query) }.map
    }

    /** Has the server tell the persons in the photo with this [key] apart, as [find] does with its subject. */
    public suspend fun findPersons(key: Long): List<PhotoPerson> {
        val path = "api/assets/${idOf(key)}/persons"
        return requests.answered { api.ask<FoundPersons>("POST", path, LONGEST_SEARCH) }.persons
    }

    private suspend fun idOf(key: Long) =
        withContext(Dispatchers.IO) { database.look { photoOf(it, key) } }
            ?: throw ApiException.Refused(404, ASSETS_NOT_FOUND, emptyList(), null, "the photo is gone")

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

    @Serializable
    private class FoundPersons(
        val persons: List<PhotoPerson>,
    )
}

/**
 * All there is to the masks in some [settings], in SQL, if any of them is of a subject. Points of strokes are many, so
 * others are not gone through.
 */
private fun treeOf(settings: String) =
    """json_tree(iif(instr($settings, '"subject"') > 0, $settings, '{}'), '$.masks')"""

/** What of that is the name of a map. */
private const val IS_MAP = "key = 'map' AND path LIKE '%.subject' AND atom IS NOT NULL"

/** Whether the phone has every map that the masks in some [settings] are of, in SQL. */
internal fun hasMapsFor(settings: String): String =
    """
    NOT EXISTS (
        SELECT 1 FROM ${treeOf(settings)} WHERE $IS_MAP AND atom NOT IN (SELECT sha256 FROM subject_maps)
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
internal fun dropMaps(connection: SQLiteConnection): Unit =
    connection.run(
        """
        DELETE FROM subject_maps WHERE sha256 NOT IN (
            SELECT atom FROM (
                SELECT asset_id, settings FROM edits
                UNION ALL SELECT asset_id, settings FROM change_edits
                UNION ALL SELECT a.id, json_extract(value, '$.settings')
                    FROM assets a, json_each(a.versions) WHERE a.versions IS NOT NULL
                UNION ALL SELECT c.asset_id, json_extract(value, '$.settings')
                    FROM change_versions c, json_each(c.namings)
            ) s, ${treeOf("s.settings")}
            WHERE $IS_MAP AND asset_id IN (SELECT id FROM assets WHERE trashed <> $AS_HIDDEN)
        )
        """,
    )
