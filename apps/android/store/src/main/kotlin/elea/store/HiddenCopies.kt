package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.ApiException
import elea.media.MediaIndex
import elea.media.MediaKey
import elea.media.hashed
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import java.io.IOException

/** A file of the phone's gallery that shows what its user hides from now on. */
public class HiddenCopy internal constructor(
    internal val media: PhoneMedia,
    internal val sha256: String,
)

/** The files of the phone with the same content as one of the [assets]. */
internal fun readCopies(
    connection: SQLiteConnection,
    assets: List<String>,
): List<HiddenCopy> =
    connection.query(
        """
        SELECT f.volume, f.media_id, f.is_video, f.sha256
        FROM phone_files f JOIN phone_volumes v ON v.name = f.volume AND v.mounted = 1
        WHERE f.sha256 IN (
            SELECT r.sha256 FROM resources r JOIN assets a ON a.key = r.asset_key
            WHERE a.id IN (SELECT value FROM json_each(?)))
        ORDER BY f.key
        """,
        jsonOf(assets),
    ) { row ->
        HiddenCopy(
            PhoneMedia(MediaKey(row.getText(0), row.getLong(1)), kindOf(row, 2)),
            row.getBlob(3).toHexString(),
        )
    }

/** Says which files with something hidden may be deleted from the phone, for good, as Android's own question does. */
public class HiddenCopies internal constructor(
    /** Asks the server which of these files it keeps, by their SHA-256. */
    private val confirm: suspend (List<String>) -> Set<String>,
) {
    /** Those of [copies] the server says it keeps; none when it cannot be asked. */
    public suspend fun safe(copies: List<HiddenCopy>): List<HiddenCopy> {
        val kept = HashSet<String>()
        try {
            copies
                .map { it.sha256 }
                .distinct()
                .chunked(CONFIRMED_AT_ONCE)
                .forEach { kept += confirm(it) }
        } catch (_: ApiException) {
            return emptyList()
        }
        return copies.filter { it.sha256 in kept }
    }

    /** Reads [copies] again: those that are still what the server says, right after that, that it keeps. */
    public suspend fun deletable(
        index: MediaIndex,
        copies: List<HiddenCopy>,
    ): List<PhoneMedia> {
        val same = withContext(Dispatchers.IO) { copies.filter { contentOf(index, it.media) == it.sha256 } }
        return safe(same).map { it.media }
    }
}

/** The SHA-256 of what [media] is made of now, with the position in it; null when it cannot be read. */
internal suspend fun contentOf(
    index: MediaIndex,
    media: PhoneMedia,
): String? {
    val context = currentCoroutineContext()
    return try {
        index.open(media.key, media.kind, locations = true).use { it.hashed { context.ensureActive() } }.sha256
    } catch (_: IOException) {
        null
    }
}
