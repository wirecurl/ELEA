package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.core.ServerInfo
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/** From which level of [Library.serverEditing] on a server draws a perspective. */
public const val PERSPECTIVE_SINCE: Int = 3

/** From which on it draws masks. */
public const val MASKS_SINCE: Int = 4

/** From which on it draws spots. */
public const val RETOUCH_SINCE: Int = 5

/** From which on it takes noise from photos and makes them sharper. */
public const val REFINING_SINCE: Int = 6

/** From which on it draws the colour ranges of masks. */
public const val MASK_COLOURS_SINCE: Int = 8

/** From which on it keeps states of a photo as versions. */
public const val VERSIONS_SINCE: Int = 9

/** From which on it draws masks of several shapes, and those left everywhere but in a range. */
public const val MASK_SHAPES_SINCE: Int = 10

/** From which on it darkens red eyes. */
public const val EYES_SINCE: Int = 11

/** From which on edits may start from the light behind a RAW. */
public const val RAW_SINCE: Int = 13

/** From which on it draws masks of the subject of a photo. */
public const val SUBJECTS_SINCE: Int = 14

/** From which on it draws masks of the sky, and of two subjects in a photo. */
public const val SKY_SINCE: Int = 15

/** From which on it draws masks of single persons. */
public const val PERSONS_SINCE: Int = 16

/** From which on it draws masks of all persons together. */
public const val EVERYONE_SINCE: Int = 17

/** From which level of [Library.serverFinding] on a server finds the subjects of photos. */
public const val FINDS_SUBJECTS: Int = 1

/** From which on it finds their sky as well. */
public const val FINDS_SKY: Int = 2

/** From which on it tells the persons in them apart as well. */
public const val FINDS_PERSONS: Int = 3

/**
 * From which level of [Library.serverSearching] on a server narrows a search by stars and keywords, and knows a smart
 * album of what has no stars or all of several keywords.
 */
public const val LABEL_FILTERS_SINCE: Int = 1

/** From which level of [Library.serverCopying] on a server makes copies to pass on. */
public const val COPYING_SINCE: Int = 1

/** From which on it copies several versions of a photo. */
public const val COPY_VERSIONS_SINCE: Int = 2

/** From which level of [Library.serverLinking] on a link gives the originals only if it is told to. */
public const val LINK_FILES_SINCE: Int = 1

/** How much of something the server can do. What it last said is kept in a [file], and so there without it, too. */
public class ServerLevel internal constructor(
    private val api: ApiClient,
    private val file: File,
    private val of: (ServerInfo) -> Int,
) {
    private val mutableLevel = MutableStateFlow(read())

    /** 0 before the server was ever asked. */
    public val level: StateFlow<Int> = mutableLevel.asStateFlow()

    /** Asks the server. Fails with an [ApiException] when it cannot be asked. */
    public suspend fun refresh() {
        val now = of(api.get<ServerInfo>("api/server"))
        if (now == mutableLevel.value) return
        mutableLevel.value = now
        withContext(Dispatchers.IO) {
            try {
                file.writeText("$now")
            } catch (_: IOException) {
                // The server says it again the next time.
            }
        }
    }

    private fun read(): Int =
        try {
            file.readText().toIntOrNull() ?: 0
        } catch (_: IOException) {
            0
        }
}
