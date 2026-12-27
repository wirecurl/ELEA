package elea.store

import elea.core.ApiException
import kotlin.time.Duration.Companion.hours
import kotlin.time.TimeMark
import kotlin.time.TimeSource

/** The most files the server says of at once whether it has them. */
private const val CHECKED_AT_ONCE = 200

/**
 * Finds out which files of the phone the server has although no asset the user sees is made of them: the user hides
 * those, so they are no entries that are only on the phone. The server hears only of files it had, or was asked about by
 * the backup.
 */
internal class PhoneFilesAtServer(
    private val database: Database,
    /** Which files with these SHA-256 hashes the server has. */
    private val held: suspend (List<String>) -> Set<String>,
    /** Has the store brought up to date, after which [settle] is called again. */
    private val refresh: suspend () -> Unit,
    private val changed: () -> Unit,
    private val time: TimeSource = TimeSource.Monotonic,
) {
    /** What the server had before the last sync. Only without an asset after it, it is something the user hides. */
    private var found = emptySet<String>()
    private var askedAgain: TimeMark? = null

    /** To be called after each sync. [backedUp] says which of these hashes the backup has brought to the server. */
    suspend fun settle(backedUp: suspend (List<String>) -> Set<String>) {
        val gone = hashes(AtServer.ASKING)
        val unknown = hashes(AtServer.UNKNOWN)
        val backed = if (unknown.isEmpty()) emptySet() else backedUp(unknown)
        val again = hiddenToAskAgain()
        val asked = (gone + backed + again).distinct()
        if (asked.isEmpty()) return
        val has =
            try {
                asked.chunked(CHECKED_AT_ONCE).flatMapTo(HashSet()) { held(it) }
            } catch (_: ApiException) {
                // They stay as they are until the next sync.
                return
            }
        if (again.isNotEmpty() || askedAgain == null) askedAgain = time.markNow()
        val (settled, new) = has.partition { it !in backed || it in found }
        val changes = set(settled, AtServer.HIDDEN) + set(asked - has, AtServer.NO)
        if (changes > 0) changed()
        found = new.toSet()
        if (new.isNotEmpty()) refresh()
    }

    /** The user may have deleted what they hid, after which the file is only on the phone. */
    private fun hiddenToAskAgain(): List<String> =
        if (askedAgain?.let { it.elapsedNow() < AGAIN } == true) emptyList() else hashes(AtServer.HIDDEN)

    private fun hashes(state: Int): List<String> =
        database.look { connection ->
            connection.query(
                """
                SELECT DISTINCT sha256 FROM phone_files
                WHERE asset_key IS NULL AND sha256 IS NOT NULL AND at_server = ?
                """,
                state,
            ) { it.getBlob(0).toHexString() }
        }

    private fun set(
        hashes: List<String>,
        state: Int,
    ): Int {
        if (hashes.isEmpty()) return 0
        return database.write { connection ->
            hashes.sumOf { hash ->
                connection
                    .query(
                        """
                        UPDATE phone_files SET at_server = ?1
                        WHERE sha256 = ?2 AND asset_key IS NULL AND at_server <> ?1 RETURNING 1
                        """,
                        state,
                        hash.hexToByteArray(),
                    ) {}
                    .size
            }
        }
    }

    private companion object {
        val AGAIN = 1.hours
    }
}
