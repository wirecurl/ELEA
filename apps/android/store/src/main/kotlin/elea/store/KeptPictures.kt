package elea.store

import androidx.sqlite.SQLiteException
import java.io.File
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap

/** Of what there are pictures on the phone, and by which id they go with it. */
internal enum class Pictured(
    /** Finds something for an id as long as the phone may keep its pictures. */
    val stays: String,
) {
    /** The faces in what the user does not hide. */
    FACES("SELECT 1 FROM faces WHERE id = ? AND asset_id NOT IN (SELECT id FROM assets WHERE trashed = $AS_HIDDEN)"),

    /** The assets the user does not hide, and their files, whose ids originals have. */
    OWN(
        """
        SELECT 1 FROM assets WHERE id = ?1 AND trashed <> $AS_HIDDEN
        UNION ALL SELECT 1 FROM resources r JOIN assets a ON a.key = r.asset_key
            WHERE r.id = ?1 AND a.trashed <> $AS_HIDDEN
        """,
    ),

    /** What the user sees through an album alone. */
    SHARED("SELECT 1 FROM online_entries WHERE asset_id = ? AND in_library = 0"),
}

/** Has the pictures in [media] go with what they show, which [database] knows. */
internal class KeptPictures(
    private val database: Database,
    private val media: MediaCache,
) {
    /**
     * Of what there may be pictures that must not be here any more. Everything at the start, since the app may have ended
     * before it deleted them, or been one that left them.
     */
    private val due: MutableSet<Pictured> = ConcurrentHashMap.newKeySet<Pictured>().apply { addAll(Pictured.entries) }

    /** Notes that some of these are gone, before [dropGone] is called. */
    fun note(vararg gone: Pictured) {
        due += gone
    }

    /** Deletes the pictures of what is gone. What fails is left to the next call. */
    fun dropGone() =
        Pictured.entries.filter(due::remove).forEach { of ->
            var done = false
            try {
                database.look { connection ->
                    connection.prepare(of.stays).use { stays ->
                        media.keep(of) { id ->
                            stays.reset()
                            stays.bind(id).step()
                        }
                    }
                }
                // They are no files, but tell as much about a photo.
                if (of == Pictured.OWN) database.write(::dropMaps)
                done = true
            } catch (_: SQLiteException) {
                // The phone is full, which the sync tells.
            } catch (_: IOException) {
                // A file could not be deleted.
            } finally {
                if (!done) due += of
            }
        }

    /**
     * The [file] just written for what has this [id], unless that went meanwhile. Whoever deletes the pictures after this
     * looked finds the file.
     */
    fun whileThere(
        of: Pictured,
        id: String,
        file: File,
    ): File? {
        if (database.look { connection -> connection.prepare(of.stays).use { it.bind(id).step() } }) return file
        file.delete()
        return null
    }
}
