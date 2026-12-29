package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.VideoTrim
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.putJsonObject

/** From which level of [Library.serverEditing] on a server trims videos. */
public const val TRIMMING_SINCE: Int = 7

/** The part of a video that shows. Its file stays as it is. */
public data class AssetTrim(
    val part: VideoTrim,
    /** Whether the server has made a video of the part alone, without which others cannot play it. */
    val state: EditState,
    /** How much later than chosen a file of the part begins, in milliseconds; 0 also while nobody knows. */
    val delayMs: Long,
)

/** What takes a trim back. */
public class TrimUndo internal constructor(
    internal val command: String,
    internal val asset: String,
    internal val before: VideoTrim?,
    internal val after: VideoTrim?,
)

/** What a player gets of a video, and what of that it is to show. */
public data class VideoExtent(
    /** The part that shows; null for all there is. */
    val part: VideoTrim? = null,
    /** Names the video the server made of the [part] alone; null while there is none. */
    internal val made: String? = null,
    /** Whether the server is to be told that the whole is wanted, as it knows of a part. */
    internal val isWhole: Boolean = false,
) {
    /** Where in the whole video it begins to play, in milliseconds. */
    public val startMs: Long get() = part?.startMs ?: 0

    /** What a player that gets the server's video has to keep to itself. */
    public val left: VideoTrim? get() = part.takeIf { made == null }

    internal val query: Map<String, String>
        get() =
            when {
                made != null -> mapOf("trim" to made)
                isWhole -> mapOf("whole" to "true")
                else -> emptyMap()
            }

    public companion object {
        /** All of a video on a server that knows trims, whatever it shows of it. */
        public val WHOLE: VideoExtent = VideoExtent(isWhole = true)
    }
}

/** One trim that a video had. */
@Serializable
public data class TrimEntry(
    val id: Long,
    /** `trimmed`, `reset`, `undone`, `takenOver`, or what only a later server knows. */
    val action: String,
    /** Null when nobody knows any more. */
    val author: Author? = null,
    @Serializable(InstantText::class) val createdAt: Long,
    /** What showed from then on; null when that was the whole video. */
    val trim: VideoTrim? = null,
    /** Whether it was undone since. */
    val undone: Boolean = false,
) {
    @Serializable
    public data class Author(
        val id: String,
        val name: String,
    )
}

@Serializable
internal class TrimHistory(
    val entries: List<TrimEntry>,
)

/** The part a video is to show, and what the server has of it. */
private class Trimming(
    /** With the queued changes; null for the whole. */
    val wanted: VideoTrim?,
    val isQueued: Boolean,
    /** Of the part the server knows; null when it shows the whole. */
    val state: EditState?,
    val made: String?,
    val delayMs: Long,
)

private fun readTrimming(
    connection: SQLiteConnection,
    id: String,
): Trimming? =
    connection
        .query(
            """
            SELECT q.change_id IS NOT NULL, iif(q.change_id IS NULL, t.start_ms, q.start_ms),
                iif(q.change_id IS NULL, t.end_ms, q.end_ms), t.state, t.rendering_id, t.delay_ms
            FROM assets a LEFT JOIN trims t ON t.asset_id = a.id
                LEFT JOIN change_trims q ON q.asset_id = a.id
                    AND q.change_id = (SELECT max(change_id) FROM change_trims WHERE asset_id = a.id)
            WHERE a.id = ?
            """,
            id,
        ) { row ->
            Trimming(
                wanted = if (row.isNull(1)) null else VideoTrim(row.getLong(1), row.getLong(2)),
                isQueued = row.getLong(0) == 1L,
                state = row.textOrNull(3)?.let { text -> EditState.entries.firstOrNull { it.text == text } },
                made = row.textOrNull(4),
                delayMs = row.longOrNull(5) ?: 0,
            )
        }.firstOrNull()

/** How the video with this [id] is trimmed, with the queued changes; null when all of it shows. */
internal fun readTrim(
    connection: SQLiteConnection,
    id: String,
): AssetTrim? {
    val trimming = readTrimming(connection, id) ?: return null
    val part = trimming.wanted ?: return null
    if (trimming.isQueued) return AssetTrim(part, EditState.PENDING, 0)
    return AssetTrim(part, trimming.state ?: EditState.PENDING, trimming.delayMs)
}

/** Whether how the video with this [id] is trimmed is on its way to the server. */
internal fun isTrimQueued(
    connection: SQLiteConnection,
    id: String,
): Boolean = readTrimming(connection, id)?.isQueued == true

/** What to play of the video with this [key]. */
internal fun readExtent(
    connection: SQLiteConnection,
    key: Long,
): VideoExtent {
    val id = connection.query("SELECT id FROM assets WHERE key = ?", key) { it.getText(0) }.singleOrNull()
    val trimming = id?.let { readTrimming(connection, it) } ?: return VideoExtent()
    return when {
        trimming.isQueued -> VideoExtent(trimming.wanted, isWhole = true)
        trimming.wanted == null -> VideoExtent()
        else -> VideoExtent(trimming.wanted, trimming.made, isWhole = trimming.made == null)
    }
}

/** How long the asset of the table `assets` shows, with the queued trims. */
internal const val SHOWN_LENGTH =
    """
    CASE
        WHEN EXISTS (SELECT 1 FROM change_trims q WHERE q.asset_id = assets.id) THEN
            (SELECT ifnull(q.end_ms - q.start_ms, assets.whole_ms) FROM change_trims q
             WHERE q.asset_id = assets.id ORDER BY q.change_id DESC LIMIT 1)
        ELSE ifnull((SELECT t.end_ms - t.start_ms FROM trims t WHERE t.asset_id = assets.id), whole_ms) END
    """

/**
 * Shows only [part] of the video with this [key], of any part before, and queues that for the server. Answers with what
 * takes it back; null when it changed nothing, or for a photo or what is in the trash. Fails with [Impossible] when the
 * video has no such part.
 */
internal fun trim(
    connection: SQLiteConnection,
    key: Long,
    part: VideoTrim,
): TrimUndo? {
    val (id, whole) =
        connection
            .query("SELECT id, whole_ms FROM assets WHERE key = ? AND is_video = 1 AND trashed = 0", key) {
                it.getText(0) to it.longOrNull(1)
            }.singleOrNull() ?: return null
    if (whole == null || !part.isValidFor(whole)) throw Impossible("invalid_trim")
    val trimming = readTrimming(connection, id) ?: return null
    val after = part.takeUnless { it.isWhole(whole) }
    // Saved again, a part the server could not make is tried once more.
    val again = after != null && !trimming.isQueued && trimming.state == EditState.FAILED
    if (after == trimming.wanted && !again) return null
    val field = if (after == null) Field.VIDEO_UNTRIM else Field.VIDEO_TRIM
    val command = insert(connection, field, value = true, assetIds = listOf(id), trims = listOf(id to after))
    apply(connection, listOf(id))
    return TrimUndo(command, id, trimming.wanted, after)
}

/** Queues what takes a trim back, and shows what was before unless the video was trimmed again since. */
internal fun undo(
    connection: SQLiteConnection,
    undo: TrimUndo,
) {
    val isStill = readTrimming(connection, undo.asset)?.let { it.wanted == undo.after } == true
    val still = if (isStill) listOf(undo.asset) else emptyList()
    insert(
        connection,
        Field.VIDEO_TRIM_UNDO,
        value = false,
        name = undo.command,
        assetIds = still,
        trims = still.map { it to undo.before },
    )
    apply(connection, still)
}

/** The part the queued [change] has a video show; null for all of it and for a change that is not about that. */
internal fun trimOf(
    connection: SQLiteConnection,
    change: Long,
): VideoTrim? =
    connection
        .query("SELECT start_ms, end_ms FROM change_trims WHERE change_id = ? AND start_ms IS NOT NULL", change) {
            VideoTrim(it.getLong(0), it.getLong(1))
        }.firstOrNull()

/** The queued trim as the command `POST /api/commands` takes. */
internal fun QueuedChange.trimCommand(): JsonObject =
    buildJsonObject {
        when (field) {
            Field.VIDEO_TRIM -> {
                val part = checkNotNull(trim)
                put("type", "setVideoTrim")
                put("assetId", assetIds.single())
                putJsonObject("trim") {
                    put("startMs", part.startMs)
                    put("endMs", part.endMs)
                }
            }

            Field.VIDEO_UNTRIM -> {
                put("type", "resetVideoTrim")
                putJsonArray("assetIds") { assetIds.forEach { add(it) } }
            }

            else -> {
                put("type", "undoVideoTrim")
                put("commandId", name)
            }
        }
    }
