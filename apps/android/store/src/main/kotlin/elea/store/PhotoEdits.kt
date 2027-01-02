package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement
import elea.core.Area
import elea.core.LightForm
import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.RedEye
import elea.core.Retouch
import elea.core.RetouchSpot
import elea.core.photoSizeOf
import elea.core.subjects
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import okio.ByteString
import java.io.File
import java.nio.ByteBuffer
import kotlin.math.roundToInt

/** What a user does to how photos are shown. Their files stay as they are. */
public sealed class EditChange {
    /**
     * Shows a photo as [edit] says and in this [colour], which is as [AssetEdit.colour], with [masks] and this
     * [retouch].
     */
    public data class Set(
        val edit: PhotoEdit,
        val colour: String,
        val masks: List<Mask> = emptyList(),
        val retouch: Retouch = Retouch.NONE,
        /** What led there since the edit the photo had, as the server takes it, for its history; null for nothing to tell. */
        val steps: String? = null,
        /** The names to keep it and the edit before under, which counts as a change of its own. */
        val keep: VersionNames? = null,
        /** The maps of the subjects in [masks], for the phone to keep with the edit. */
        val maps: List<ByteString> = emptyList(),
        /**
         * The colour the photo had when somebody began to edit it, as what a later app did to that since must not get lost.
         * Null for what takes the place of whatever the photo shows.
         */
        val from: String? = null,
    ) : EditChange()

    /** Turns photos as they are shown clockwise by so many [quarters], on top of the edits they have. */
    public data class Turn(
        val quarters: Int,
    ) : EditChange()

    /** Gives photos the light and colour of another in place of their own, which is as [AssetEdit.colour]. */
    internal data class Paste(
        val colour: String,
    ) : EditChange()

    /** Shows photos as their files are again. */
    public data object Reset : EditChange()
}

/** Which of some photos a style can be laid on, in their order, and how many of the others there are. */
public class Stylable(
    public val keys: List<Long>,
    public val videos: Int,
    /** Photos with an edit only a later app knows. */
    public val later: Int,
)

/** What a style is laid on: a photo with the [edit] and the [colour] it has, which is as [AssetEdit.colour]. */
public class Unstyled(
    public val key: Long,
    public val edit: PhotoEdit,
    public val colour: String,
    /** The size of its file; null when nobody knows it. */
    public val size: PhotoSize?,
    public val masks: List<Mask> = emptyList(),
)

/** A photo and its [colour] with a style that was laid on it [before]. */
public class Restyled(
    public val before: Unstyled,
    public val colour: String,
)

/** What came of laying a style on photos. */
public sealed interface Restyling {
    /** All of them have it; [undo] is null when that changed nothing. */
    public class Done(
        public val undo: EditUndo?,
    ) : Restyling

    /** None of them has it, as those with these [keys] were edited since. */
    public class Overtaken(
        public val keys: List<Long>,
    ) : Restyling
}

/** Whether the server shows an edit. */
public enum class EditState(
    internal val text: String,
) {
    /** The server has yet to hear of it, or to draw it. */
    PENDING("pending"),
    READY("ready"),

    /** The server could not draw it. */
    FAILED("failed"),
}

/** The edit of a photo. */
public data class AssetEdit(
    val settings: PhotoEdit,
    /** Whether [settings] are all there are. A newer app may have made others, which must not get lost. */
    val isKnown: Boolean,
    /** Whether light or colour are changed too. */
    val isAdjusted: Boolean,
    /**
     * Light and colour: JSON with `adjustments` and `style` as the server has them, either left out when there is none, and
     * `raw` where they start from the light behind a RAW.
     */
    val colour: String,
    val masks: List<Mask>,
    val retouch: Retouch,
    val state: EditState,
)

/** What takes edits back. */
public class EditUndo internal constructor(
    internal val done: List<Done>,
) {
    /** A command, and the settings each photo had before and has after it. */
    internal class Done(
        val command: String,
        val photos: List<Replaced>,
    )

    internal class Replaced(
        val asset: String,
        val before: EditSettings?,
        val after: EditSettings?,
        /** What takes back the names that came with it. */
        val names: List<Naming> = emptyList(),
    )

    /** How many photos were edited. */
    public val count: Int get() = done.sumOf { it.photos.size }
}

/** What gives a photo its light and colour. */
public class EditLight(
    /** As [AssetEdit.colour], without a style. */
    public val colour: String,
    /** The table of the look among them, if it is an imported one. */
    public val table: ByteArray?,
    public val masks: List<Mask>,
    /** The longer side of the file in pixels, by which noise and sharpness are smaller in a picture of it; 0 if unknown. */
    public val longest: Int,
    /** The light behind the photo, for an edit that starts from it and as long as the phone has it. */
    public val sensor: SensorLight.Found? = null,
    /** The maps of the subjects that [masks] are of, by their names. */
    public val maps: Map<String, ByteArray> = emptyMap(),
)

/** What the server knows of edits that this has to be told. */
public interface EditRules {
    /** Whether two states, each as [PhotoState.text], are the same to the server, however they are written. */
    public fun isSame(
        one: String,
        other: String,
    ): Boolean

    /**
     * What only a later app knows of a [state], which is as [PhotoState.text], whatever else is in it: JSON that is the
     * same for two of them as long as nobody changed that. Null for nothing.
     */
    public fun unknownOf(state: String): String?

    /**
     * A [colour] as it is copied to a photo that [had] another one and keeps its [masks], both as [AssetEdit.colour]. It
     * may start from the light behind that photo only if it [has a RAW][hasRaw].
     */
    public fun copied(
        colour: String,
        had: String,
        masks: List<Mask>,
        hasRaw: Boolean,
    ): String
}

/** Draws photos as they are edited, which the phone does itself until the server has. */
public interface EditPainter : EditRules {
    /** Whether it knows the look in this [AssetEdit.colour]. Otherwise it draws photos without any of their light. */
    public fun knows(colour: String): Boolean

    /** Whether a [file] of the phone has colours that a preview in sRGB lacks. */
    public suspend fun isWide(file: PhoneFile): Boolean

    /**
     * The photo in [file] retouched, then as [edit] says, as a JPEG that fits [side] pixels; null when that cannot be
     * drawn.
     */
    public suspend fun draw(
        file: File,
        retouch: Retouch,
        edit: PhotoEdit,
        light: EditLight?,
        side: Int,
    ): ByteArray?

    /** The same of a file of the phone. */
    public suspend fun draw(
        file: PhoneFile,
        retouch: Retouch,
        edit: PhotoEdit,
        light: EditLight?,
        side: Int,
    ): ByteArray?
}

/**
 * The settings of an edit as the server has them, also those this app does not know, and among them the style that is in
 * the light and colour, which the server keeps beside them.
 */
internal class EditSettings private constructor(
    private val json: JsonObject,
    val edit: PhotoEdit,
    /** Whether [edit] says how the photo lies and what of it is left; else that is in no form this app can read. */
    private val isPlaced: Boolean = true,
) {
    /** The same where what cannot be read is out of the way of what is set anew. */
    private val kept = if (isPlaced) json else JsonObject(json - KNOWN + (UNREAD to json))

    /** None also when a later app made some, which are then among what this one does not know. */
    val masks: List<Mask> = json[MASKS]?.let(Mask::allKnown).orEmpty()

    /** The same goes for its spots and for its eyes. */
    val retouch: Retouch =
        Retouch(
            json[SPOTS]?.let(RetouchSpot::allKnown).orEmpty(),
            json[EYES]?.let(RedEye::allKnown).orEmpty(),
        )

    /** The way in which it starts from the light behind a RAW; 0 for one that starts from the picture. */
    private val raw =
        json[RAW]?.let { way -> (way as? JsonPrimitive)?.takeUnless { it.isString }?.intOrNull ?: UNKNOWN_RAW } ?: 0

    /** What this app does not know: beside the settings, and in those that are made of several numbers. */
    private val others =
        mapOf("" to kept - KNOWN - ADJUSTMENTS - STYLE - knownFields()) +
            PARTS.mapValues { (name, known) -> (json[name] as? JsonObject)?.minus(known).orEmpty() }

    private fun knownFields() =
        mapOf(MASKS to masks, SPOTS to retouch.spots, EYES to retouch.eyes)
            .filter { (name, known) -> known.isNotEmpty() || json[name].isEmpty }
            .keys + listOf(RAW).filter { raw in 0..RAW_PROCESS }

    /** Light and colour, as they came. */
    private val adjustments = json[ADJUSTMENTS]?.takeUnless { it == JsonObject(emptyMap()) }

    /** Whether light and colour and the style in them are in the form this app reads. */
    val hasReadableLight: Boolean = LightForm.isReadable(json[ADJUSTMENTS], json[STYLE])

    val isKnown: Boolean get() = hasReadableLight && others.values.all { it.isEmpty() }

    /** What only tells how the masks change light is no change of its own. */
    val isAdjusted: Boolean get() = adjustments != null && (adjustments as? JsonObject)?.keys != setOf(PROCESS)

    val isFromLight: Boolean get() = raw != 0

    /** Light and colour of the photo as [EditLight.colour]; null when neither they nor a mask change any. */
    val light: String?
        get() =
            if (adjustments == null && masks.isEmpty()) {
                null
            } else {
                JsonObject(
                    listOfNotNull(
                        adjustments?.let { ADJUSTMENTS to it },
                        json[RAW]?.takeIf { raw != 0 }?.let { RAW to it },
                    ).toMap(),
                ).toString()
            }

    /** The table that drawing them needs, by its SHA-256; null when it needs none. */
    val table: String? get() = (adjustments?.member(LOOK)?.get(LUT) as? JsonPrimitive)?.contentOrNull

    /** The names of the maps of the subjects that masks are of. */
    val maps: List<String> get() = masks.subjects.map { it.map }

    val text: String get() = json.toString()

    val colour: String
        get() = JsonObject(json.filterKeys { it in COLOUR && (it != RAW || raw != 0) }).toString()

    /** The settings and the style as the server takes them. */
    val toSend: Pair<JsonObject, JsonElement?> get() = JsonObject(json - STYLE) to json[STYLE]

    /** Whether the photo shows as its file is, with nothing left of a style either. */
    val isNone: Boolean get() = of(PhotoEdit.NONE).let { turnsFrom(it) == 0 && hasLightOf(it) }

    /**
     * The same with another [edit], the light and colour it has, and what this app does not know. It says so when there
     * is no perspective: the server refuses an edit without a word of the one a photo has, as an older app lost it.
     */
    fun with(edit: PhotoEdit): EditSettings {
        val known = format.encodeToJsonElement(edit).jsonObject
        val tilt = known.getValue(PERSPECTIVE).jsonObject.filterValues { it != JsonPrimitive(0.0) }
        val parts =
            mapOf(CROP to known.getValue(CROP).jsonObject, PERSPECTIVE to tilt)
                .mapValues { (name, numbers) -> JsonObject(others.getValue(name) + numbers) }
        return EditSettings(JsonObject(kept - KNOWN + known + parts), edit)
    }

    /** The same with this [colour] in place of its own. As with a perspective, it says so when that is of the picture. */
    fun with(colour: String): EditSettings {
        val fields = Json.parseToJsonElement(colour).jsonObject.filterKeys { it in COLOUR }
        val none = if (RAW in fields) emptyMap() else mapOf(RAW to JsonPrimitive(0))
        return EditSettings(JsonObject(json - COLOUR + fields + none), edit)
    }

    /** The same with the [colour] of another photo in place of its own, but for how its exposed masks change light. */
    fun withCopied(colour: String): EditSettings {
        val copied = with(colour)
        if (masks.none { it.isExposed }) return copied
        val process = (adjustments as? JsonObject)?.get(PROCESS)

        fun JsonElement?.settled() =
            JsonObject((this as? JsonObject).orEmpty() - PROCESS + listOfNotNull(process?.let { PROCESS to it }))
        val fields = copied.json.toMutableMap()
        fields[ADJUSTMENTS] = fields[ADJUSTMENTS].settled()
        if (fields[ADJUSTMENTS] == JsonObject(emptyMap())) fields.remove(ADJUSTMENTS)
        (fields[STYLE] as? JsonObject)?.let { style ->
            fields[STYLE] =
                JsonObject(style + listOf(OWN, FITTED).filter { it in style }.associateWith { style[it].settled() })
        }
        return EditSettings(JsonObject(fields), edit)
    }

    /** The same with these [masks]. As with a perspective, it says so when there are none. */
    fun with(masks: List<Mask>): EditSettings =
        EditSettings(JsonObject(json + (MASKS to Json.encodeToJsonElement(masks))), edit)

    /** The same with this [retouch], and as with masks. */
    fun with(retouch: Retouch): EditSettings {
        val lists =
            mapOf(
                SPOTS to Json.encodeToJsonElement(retouch.spots),
                EYES to Json.encodeToJsonElement(retouch.eyes),
            )
        return EditSettings(JsonObject(json + lists), edit)
    }

    /**
     * By how many quarters the picture of [other] is turned clockwise to be the one of this, whatever their light and
     * colour; null if that is not all.
     */
    fun turnsFrom(other: EditSettings): Int? =
        if (others == other.others && retouch == other.retouch) edit.turnsFrom(other.edit) else null

    fun hasLightOf(other: EditSettings): Boolean =
        adjustments == other.adjustments && masks == other.masks && raw == other.raw

    /** Whether all but how they are turned and cropped is the same in both. */
    fun hasPixelsOf(other: EditSettings): Boolean = hasLightOf(other) && retouch == other.retouch

    fun isLike(other: EditSettings): Boolean =
        turnsFrom(other) == 0 && hasLightOf(other) && json[STYLE] == other.json[STYLE]

    /** Whether a photo is in the same state with both, which [isSame] knows of all but settings of a later app. */
    fun isStateOf(
        other: EditSettings,
        isSame: StateComparison,
    ): Boolean = json == other.json || (isKnown && other.isKnown && isSame(text, other.text))

    companion object {
        private const val CROP = "crop"
        const val PERSPECTIVE = "perspective"
        const val MASKS = "masks"
        const val SPOTS = "retouch"
        const val EYES = "eyes"
        const val RAW = "raw"

        /** One written in a form that it does not. */
        private const val UNKNOWN_RAW = -1
        private const val ADJUSTMENTS = "adjustments"
        private const val STYLE = "style"
        private const val OWN = "own"
        private const val FITTED = "fitted"
        private const val PROCESS = "process"
        private val COLOUR = setOf(ADJUSTMENTS, STYLE, RAW)
        private const val LOOK = "look"
        private const val LUT = "lut"
        private const val UNREAD = "unread"
        private val KNOWN = setOf("mirrored", "quarterTurns", "straighten", CROP, PERSPECTIVE)
        private val PARTS =
            mapOf(
                CROP to setOf("left", "top", "width", "height"),
                PERSPECTIVE to setOf("vertical", "horizontal"),
            )
        private val format =
            Json {
                ignoreUnknownKeys = true
                encodeDefaults = true
            }

        private fun JsonElement.member(name: String) = ((this as? JsonObject)?.get(name) as? JsonObject).orEmpty()

        private val JsonElement?.isEmpty: Boolean get() = this == null || this == JsonArray(emptyList())

        /** [light] is as [EditSettings.light] gives it. */
        fun of(
            edit: PhotoEdit,
            light: String? = null,
            masks: List<Mask> = emptyList(),
            retouch: Retouch = Retouch.NONE,
        ): EditSettings {
            val fields = light?.let { Json.parseToJsonElement(it).jsonObject } ?: JsonObject(emptyMap())
            val plain = EditSettings(fields, edit).with(edit)
            val masked = if (masks.isEmpty()) plain else plain.with(masks)
            return if (retouch.isEmpty) masked else masked.with(retouch)
        }

        /** The [settings] and the [style] of the server as [of] takes them. */
        fun textOf(
            settings: JsonObject,
            style: JsonObject?,
        ): String = JsonObject(if (style == null) settings else settings + (STYLE to style)).toString()

        /** Settings in no form this app can read are ones it does not know. */
        fun of(text: String): EditSettings {
            val json = Json.parseToJsonElement(text).jsonObject
            return try {
                EditSettings(json, format.decodeFromJsonElement(json))
            } catch (_: SerializationException) {
                EditSettings(json, PhotoEdit.NONE, isPlaced = false)
            }
        }
    }
}

/** No settings are those that change nothing. */
private fun EditSettings?.orNone() = this ?: EditSettings.of(PhotoEdit.NONE)

private fun EditSettings.orNull() = takeUnless { it.isNone }

/** No settings, and the word for each that there is none of it. */
private fun nothing() =
    EditSettings
        .of(PhotoEdit.NONE)
        .with(colour = "{}")
        .with(emptyList<Mask>())
        .with(Retouch.NONE)

/** What the phone draws of a photo itself while the server shows another picture than its edit asks for. */
internal class Redrawn(
    val edit: PhotoEdit,
    /** Whether [edit] is about the photo's file, rather than about the picture the server shows of it. */
    val isOfFile: Boolean,
    /** The light and colour to give the file with its [masks]; null for none or what the phone cannot draw. */
    val light: String? = null,
    val masks: List<Mask> = emptyList(),
    /** What to draw on the file before anything else. */
    val retouch: Retouch = Retouch.NONE,
    /** The table that needs, by its SHA-256; null when it needs none. */
    val table: String? = null,
    /** The maps that [masks] need, by their SHA-256. */
    val maps: List<String> = emptyList(),
    /** Whether [light] starts from the one behind the photo rather than from its picture. */
    val isFromLight: Boolean = false,
)

/** What a photo should show and what the server shows of it. */
private class Editing(
    /** The settings it has after the queued changes; null without an edit. */
    val wanted: EditSettings?,
    val isQueued: Boolean,
    val state: EditState?,
    /** Whether the server shows a picture it drew. */
    val isRendered: Boolean,
    /** The settings that picture was drawn of, those of the file for none; null when nobody knows. */
    val shown: EditSettings?,
    /** Whether the phone has the table that the light and colour of [wanted] may need. */
    val hasTable: Boolean,
    /** Whether it has the maps of all subjects that the masks of [wanted] are of. */
    val hasMaps: Boolean,
) {
    fun redrawn(): Redrawn? {
        // The photo keeps what it shows when the server cannot do it.
        if (!isQueued && state == EditState.FAILED) return null
        val wanted = wanted.orNone()
        val light = wanted.light?.takeIf { wanted.table == null || hasTable }
        val lacksLight = wanted.light != null && light == null
        val turns = shown?.takeIf { lacksLight || wanted.hasLightOf(it) }?.let(wanted::turnsFrom)
        return when {
            turns == 0 -> null
            turns != null -> Redrawn(PhotoEdit(quarterTurns = turns), isOfFile = !isRendered)
            !wanted.isKnown -> null
            lacksLight && shown == null -> null
            else -> litFrom(shown, wanted) ?: drawnFromFile(wanted, light)
        }
    }

    /** Null when that would leave out a mask without a word. */
    private fun drawnFromFile(
        wanted: EditSettings,
        light: String?,
    ): Redrawn? =
        if (hasMaps) {
            Redrawn(wanted.edit, isOfFile = true, light, wanted.masks, wanted.retouch)
        } else {
            null
        }

    /**
     * Has the light, colour and retouching of the picture the server shows, where that has them and all of the photo.
     */
    private fun litFrom(
        shown: EditSettings?,
        wanted: EditSettings,
    ): Redrawn? =
        if (isRendered && shown != null && drawsMore(wanted) && wanted.hasPixelsOf(shown)) {
            wanted.edit.after(shown.edit)?.let { Redrawn(it, isOfFile = false) }
        } else {
            null
        }

    /** Whether drawing it takes more than turning and cropping the file. */
    private fun drawsMore(wanted: EditSettings) = wanted.light != null || !wanted.retouch.isEmpty
}

/** The settings of a photo after the queued changes. */
private const val WANTED = "iif(q.change_id IS NULL, e.settings, q.settings)"

private val EDITING =
    """
    SELECT e.settings, e.state, e.rendering_id IS NOT NULL, e.rendered, q.change_id IS NOT NULL, q.settings,
        EXISTS (
            SELECT 1 FROM look_tables WHERE sha256 = json_extract($WANTED, $TABLE_OF_LOOK)
        ),
        ${hasMapsFor(WANTED)}
    FROM assets a LEFT JOIN edits e ON e.asset_id = a.id
        LEFT JOIN change_edits q ON q.asset_id = a.id
            AND q.change_id = (SELECT max(change_id) FROM change_edits WHERE asset_id = a.id)
    WHERE a.id = ?
    """

private fun editingOf(row: SQLiteStatement): Editing {
    val isQueued = row.getLong(4) == 1L
    val isRendered = row.getLong(2) == 1L
    return Editing(
        wanted =
            if (isQueued) {
                row.textOrNull(5)?.let(EditSettings::of)?.orNull()
            } else {
                row
                    .textOrNull(0)
                    ?.let(EditSettings::of)
            },
        isQueued = isQueued,
        state = row.textOrNull(1)?.let { text -> EditState.entries.firstOrNull { it.text == text } },
        isRendered = isRendered,
        shown = if (isRendered) row.textOrNull(3)?.let(EditSettings::of) else EditSettings.of(PhotoEdit.NONE),
        hasTable = row.getLong(6) == 1L,
        hasMaps = row.getLong(7) == 1L,
    )
}

private fun readEditing(
    connection: SQLiteConnection,
    id: String,
): Editing? = connection.query(EDITING, id, row = ::editingOf).firstOrNull()

/** The settings the photo with this [id] has after the queued changes, those of its file for none. */
internal fun readSettings(
    connection: SQLiteConnection,
    id: String,
): EditSettings = readEditing(connection, id)?.wanted.orNone()

/** The edit of the asset with this [id], with the queued changes; null when it shows its file. */
internal fun readEdit(
    connection: SQLiteConnection,
    id: String,
): AssetEdit? {
    val editing = readEditing(connection, id) ?: return null
    val wanted = editing.wanted ?: return null
    val state = if (editing.isQueued) EditState.PENDING else editing.state ?: EditState.PENDING
    return AssetEdit(wanted.edit, wanted.isKnown, wanted.isAdjusted, wanted.colour, wanted.masks, wanted.retouch, state)
}

/** What the phone draws of the asset with this [id]; null when it shows what the server has. */
internal fun readRedrawn(
    connection: SQLiteConnection,
    id: String,
): Redrawn? =
    connection
        .query("SELECT settings, of_file FROM redrawn WHERE asset_id = ?", id) {
            val settings = EditSettings.of(it.getText(0))
            settings.run {
                Redrawn(edit, isOfFile = it.getLong(1) == 1L, light, masks, retouch, table, maps, isFromLight)
            }
        }.firstOrNull()

/** The size the server gives the picture of an asset. */
private fun readShownSize(
    connection: SQLiteConnection,
    id: String,
): PhotoSize? =
    connection
        .query(
            """
            SELECT iif(r.asset_id IS NULL, a.width, r.width), iif(r.asset_id IS NULL, a.height, r.height)
            FROM assets a LEFT JOIN redrawn r ON r.asset_id = a.id WHERE a.id = ?
            """,
            id,
        ) { if (it.isNull(0) || it.isNull(1)) null else PhotoSize(it.getLong(0).toInt(), it.getLong(1).toInt()) }
        .firstOrNull()

/** The size of the photo with this [id] as its file is displayed; null when nobody knows it. */
internal fun readFileSize(
    connection: SQLiteConnection,
    id: String,
): PhotoSize? {
    val editing = readEditing(connection, id) ?: return null
    val seen = readShownSize(connection, id) ?: return null
    if (!editing.isRendered) return seen
    val key = connection.query("SELECT key FROM assets WHERE id = ?", id) { it.getLong(0) }.single()
    val file = readAsset(connection, key)?.file?.pixels
    val drawn = editing.shown?.edit ?: return file
    val turned =
        PhotoSize((seen.width / drawn.crop.width).roundToInt(), (seen.height / drawn.crop.height).roundToInt())
    return photoSizeOf(file, turned.turned(drawn.quarterTurns))
}

private val Resource.pixels get() = if (width == null || height == null) null else PhotoSize(width, height)

/**
 * Takes a place in the picture the server shows of the asset with this [id] to where that is in the one the phone draws
 * of it; null when it shows the server's.
 */
internal fun readPlacing(
    connection: SQLiteConnection,
    id: String,
): ((Area) -> Area)? {
    val redrawn = readRedrawn(connection, id) ?: return null
    val size =
        (if (redrawn.isOfFile) readFileSize(connection, id) else readShownSize(connection, id)) ?: return { NOWHERE }
    if (!redrawn.isOfFile) return { redrawn.edit.placeOf(it, size).clipped() }
    val shown = readEditing(connection, id)?.shown?.takeIf { it.isKnown } ?: return { NOWHERE }
    return { redrawn.edit.placeOf(shown.edit.partAt(it, size), size).clipped() }
}

/** What lies in the picture; a part outside is an empty one at its edge, as from the server. */
private fun Area.clipped(): Area {
    val (from, down) = left.coerceIn(0.0, 1.0) to top.coerceIn(0.0, 1.0)
    return Area(from, down, (left + width).coerceIn(0.0, 1.0) - from, (top + height).coerceIn(0.0, 1.0) - down)
}

/**
 * Has photos show what the phone draws for as long as the server shows another picture than their edits ask for. What
 * the server said of the size, the hash and the motion is put aside in the table `redrawn` for those few.
 */
internal class EditOverlay(
    private val connection: SQLiteConnection,
) : AutoCloseable {
    private val isIdle =
        connection
            .query("SELECT EXISTS (SELECT 1 FROM redrawn) OR EXISTS (SELECT 1 FROM change_edits)") { it.getLong(0) }
            .single() == 0L
    private val statements = ArrayList<SQLiteStatement>()

    private fun prepared(sql: String) = lazy { connection.prepare(sql).also(statements::add) }

    private val editing by prepared(EDITING)
    private val giveBack by prepared(
        """
        UPDATE assets SET (width, height, thumbhash, live) = (r.width, r.height, r.thumbhash, r.live)
        FROM redrawn r WHERE r.asset_id = assets.id AND assets.id = ?
        """,
    )
    private val forget by prepared("DELETE FROM redrawn WHERE asset_id = ?")
    private val putAside by prepared(
        """
        INSERT INTO redrawn (asset_id, width, height, thumbhash, live, settings, of_file)
        SELECT id, width, height, thumbhash, live, ?2, ?3 FROM assets WHERE id = ?1
        """,
    )

    // Its motion would show what a crop took away.
    private val show by prepared(
        """
        UPDATE assets SET width = ?2, height = ?3, live = 0, thumbhash = CAST(ifnull(thumbhash, x'') || ?4 AS BLOB)
        WHERE id = ?1
        """,
    )

    /** The server has just said anew what the asset shows, with an edit or without one. */
    fun arrived(
        assetId: String,
        isEdited: Boolean,
    ) {
        if (isIdle && !isEdited) return
        forget.again(assetId)
        lay(assetId)
    }

    fun apply(assetId: String) {
        if (isIdle) return
        giveBack.again(assetId)
        forget.again(assetId)
        lay(assetId)
    }

    private fun lay(assetId: String) {
        editing.reset()
        val redrawn =
            editing
                .bind(assetId)
                .rows(::editingOf)
                .firstOrNull()
                ?.redrawn() ?: return
        val settings = redrawn.run { EditSettings.of(edit, light, masks, retouch) }.text
        val size = (if (redrawn.isOfFile) readFileSize(connection, assetId) else readShownSize(connection, assetId))
        val shown = size?.let(redrawn.edit::sizeOf)
        putAside.again(assetId, settings, redrawn.isOfFile)
        // Decoders ignore what follows a thumbhash, so a few bytes make it another picture.
        val mark = ByteBuffer.allocate(Int.SIZE_BYTES).putInt("${redrawn.isOfFile}$settings".hashCode()).array()
        show.again(assetId, shown?.width, shown?.height, mark)
    }

    override fun close() = statements.forEach { it.close() }
}

/**
 * Shows [change] on the photos with these [keys] and queues it for the server, all or none. Videos, what is in the trash
 * and what it changes nothing about are left out. Answers with what takes it back, null when it changed nothing. Fails
 * with [Impossible] when it would lose settings this app does not know.
 */
internal fun enqueue(
    connection: SQLiteConnection,
    change: EditChange,
    keys: LongArray,
    rules: EditRules,
): EditUndo? {
    val keep = (change as? EditChange.Set)?.keep
    (change as? EditChange.Set)?.maps?.forEach { keepMap(connection, it.sha256().hex(), it.toByteArray()) }
    val named = HashMap<String, List<Naming>>()
    val replaced =
        photosAmong(connection, keys).mapNotNull { (_, id) ->
            val editing = readEditing(connection, id) ?: return@mapNotNull null
            val before = editing.wanted
            val after = change.of(before, rules) { readHasRaw(connection, id) }?.orNull()
            // Saved again, an edit the server could not draw is tried once more.
            val again = change is EditChange.Set && !editing.isQueued && editing.state == EditState.FAILED
            if (after.orNone().isLike(before.orNone()) && !again && keep == null) return@mapNotNull null
            val namings =
                keep?.let { namingsOf(connection, id, it, before.orNone(), after.orNone(), rules::isSame) }.orEmpty()
            named[id] = namings
            EditUndo.Replaced(id, before, after, undoing(connection, id, namings, rules::isSame))
        }
    return queue(connection, replaced, MAX_COMMAND_ASSETS) { photos ->
        val field = change.field(photos)
        // An edit that ends at the file says of what there is none. One of an earlier app did not say it of all.
        val none = if (field == Field.PHOTO_EDIT) nothing() else null
        insert(
            connection,
            field,
            value = true,
            assetIds = photos.map { it.asset },
            quarterTurns = (change as? EditChange.Turn)?.quarters?.mod(4),
            edits = photos.map { it.asset to (it.after ?: none) },
            replaces = if (field == Field.PHOTO_EDIT) replacedBy(connection, photos, rules) else emptyMap(),
            steps = (change as? EditChange.Set)?.steps,
            style = (change as? EditChange.Paste)?.let { replacing(it.colour) },
            namings = photos.singleOrNull()?.let { named[it.asset] }.orEmpty(),
        )
    }
}

/**
 * What only a later app knows of the edits the server has of each of [photos] and of those on their way to it, as a list.
 * Each of them can be the last one by the time another change is sent.
 */
private fun replacedBy(
    connection: SQLiteConnection,
    photos: List<EditUndo.Replaced>,
    rules: EditRules,
): Map<String, String> =
    photos
        .associate { photo ->
            val states =
                connection.query(
                    """
                    SELECT settings FROM edits WHERE asset_id = ?1
                    UNION SELECT settings FROM change_edits WHERE asset_id = ?1 AND settings IS NOT NULL
                    """,
                    photo.asset,
                ) { it.getText(0) }
            photo.asset to states.mapNotNull(rules::unknownOf).distinct()
        }.filterValues { it.isNotEmpty() }
        .mapValues { (_, unknown) -> JsonArray(unknown.map(Json::parseToJsonElement)).toString() }

/** Shows [photos] as they are after a change that [insert] queues, for so many at once; null for none. */
private fun queue(
    connection: SQLiteConnection,
    photos: List<EditUndo.Replaced>,
    atOnce: Int,
    insert: (List<EditUndo.Replaced>) -> String,
): EditUndo? {
    val done = photos.chunked(atOnce).map { EditUndo.Done(insert(it), it) }
    apply(connection, photos.map { it.asset })
    return if (done.isEmpty()) null else EditUndo(done)
}

/** So few photos to a command that the server, which fits a style to each, does not keep other changes waiting. */
internal const val STYLED_AT_ONCE = 100

/** Those in the trash are not counted. */
internal fun stylableAmong(
    connection: SQLiteConnection,
    keys: LongArray,
): Stylable {
    val photos = photosAmong(connection, keys)
    val (known, later) = photos.partition { (_, id) -> readEditing(connection, id)?.wanted?.isKnown != false }
    val videos =
        connection.prepare("SELECT 1 FROM assets WHERE key = ? AND is_video = 1 AND trashed = 0").use { find ->
            keys.distinct().count { key ->
                find.reset()
                find.bind(key).step()
            }
        }
    return Stylable(known.map { it.first }, videos, later.size)
}

/** The photo with this [key] for a style; null when it is gone, in the trash or edited by a later app. */
internal fun readUnstyled(
    connection: SQLiteConnection,
    key: Long,
): Unstyled? {
    val (_, id) = photosAmong(connection, longArrayOf(key)).singleOrNull() ?: return null
    val settings = readEditing(connection, id)?.wanted.orNone()
    if (!settings.isKnown) return null
    return Unstyled(key, settings.edit, settings.colour, readFileSize(connection, id), settings.masks)
}

/**
 * Shows [photos] with the [style] that was laid on each, an `EditStyle` of the server on any photo, and queues that, all
 * or none. Those that are gone or in the trash by now, and those it changes nothing about, are left out.
 */
internal fun restyle(
    connection: SQLiteConnection,
    photos: List<Restyled>,
    style: String,
): Restyling {
    val there =
        photos.mapNotNull { photo ->
            photosAmong(connection, longArrayOf(photo.before.key)).singleOrNull()?.let { (_, id) ->
                Triple(id, readEditing(connection, id)?.wanted, photo)
            }
        }
    val overtaken =
        there.filterNot { (_, now, photo) ->
            // Its masks and retouching stay whatever its style is.
            val (masks, retouch) = now.orNone().run { masks to retouch }
            now.orNone().isLike(
                photo.before.run {
                    EditSettings
                        .of(edit)
                        .with(colour)
                        .with(masks)
                        .with(retouch)
                },
            )
        }
    if (overtaken.isNotEmpty()) return Restyling.Overtaken(overtaken.map { (_, _, photo) -> photo.before.key })
    val replaced =
        there.mapNotNull { (id, before, photo) ->
            val after = before.orNone().with(photo.colour)
            val isSame = after.isLike(before.orNone()) || (after.isNone && before.orNone().isNone)
            if (isSame) null else EditUndo.Replaced(id, before, after.orNull())
        }
    val asked = asked(Json.parseToJsonElement(style).jsonObject)
    val undo =
        queue(connection, replaced, STYLED_AT_ONCE) { some ->
            insert(
                connection,
                Field.PHOTO_STYLE,
                value = true,
                assetIds = some.map { it.asset },
                edits = some.map { it.asset to it.after },
                style = asked,
            )
        }
    return Restyling.Done(undo)
}

/** What `adjustPhotos` needs of a [style] beside the photos, each of which the server fits it to itself. */
private fun asked(style: JsonObject): String =
    buildJsonObject {
        put("adjustments", style["adjustments"] ?: JsonObject(emptyMap()))
        listOf("strength", "exact", "name").forEach { field -> style[field]?.let { put(field, it) } }
        put("mode", "style")
    }.toString()

/** What `adjustPhotos` needs beside the photos to give them this [colour] of another. */
private fun replacing(colour: String): String =
    buildJsonObject {
        Json.parseToJsonElement(colour).jsonObject.forEach { (field, value) -> put(field, value) }
        put("strength", 100.0)
        put("mode", "replace")
    }.toString()

/** The light and colour of the one photo among those with these [keys]; null when it has none of its own. */
internal fun readColour(
    connection: SQLiteConnection,
    keys: LongArray,
): String? {
    val (_, id) = photosAmong(connection, keys).singleOrNull() ?: return null
    return readEditing(connection, id)?.wanted?.takeIf { it.isAdjusted }?.colour
}

/** The id of the photo with this [key]; null for a video and in the trash. */
internal fun photoOf(
    connection: SQLiteConnection,
    key: Long,
): String? = photosAmong(connection, longArrayOf(key)).singleOrNull()?.let { (_, id) -> id }

/** The keys and ids of those that are no videos and not in the trash. */
private fun photosAmong(
    connection: SQLiteConnection,
    keys: LongArray,
): List<Pair<Long, String>> =
    connection.prepare("SELECT id FROM assets WHERE key = ? AND is_video = 0 AND trashed = 0").use { find ->
        keys.distinct().mapNotNull { key ->
            find.reset()
            if (find.bind(key).step()) key to find.getText(0) else null
        }
    }

private fun EditChange.of(
    before: EditSettings?,
    rules: EditRules,
    hasRaw: () -> Boolean,
): EditSettings? =
    when (this) {
        is EditChange.Set -> {
            if (before?.isKnown == false || overlooks(before, rules)) throw Impossible("unknown_edit")
            before
                .orNone()
                .with(edit)
                .with(colour)
                .with(masks)
                .with(retouch)
        }

        is EditChange.Turn -> {
            before.orNone().let { it.with(it.edit.turnedBy(quarters)) }
        }

        is EditChange.Paste -> {
            val old = before.orNone()
            if (!old.hasReadableLight) throw Impossible("unknown_edit")
            old.withCopied(rules.copied(colour, old.colour, old.masks, hasRaw()))
        }

        EditChange.Reset -> {
            null
        }
    }

/** Whether it would lose what a later app did to the light and colour [now] there since it was begun. */
private fun EditChange.Set.overlooks(
    now: EditSettings?,
    rules: EditRules,
): Boolean {
    if (from == null || now == null) return false

    fun unknownOf(settings: EditSettings) = rules.unknownOf(settings.text)?.let(Json::parseToJsonElement)
    val unknown = unknownOf(now) ?: return false
    return listOf(from, colour).none { unknownOf(EditSettings.of(PhotoEdit.NONE).with(it)) == unknown }
}

private fun EditChange.field(photos: List<EditUndo.Replaced>) =
    when {
        this is EditChange.Turn -> Field.PHOTO_TURN

        this is EditChange.Paste -> Field.PHOTO_STYLE

        // Only an edit can tell its steps and names, also one that ends at the file as it is.
        this is EditChange.Set && (steps != null || keep != null) -> Field.PHOTO_EDIT

        photos.all { it.after == null } -> Field.PHOTO_RESET

        else -> Field.PHOTO_EDIT
    }

/** Queues what takes edits back, and shows what was before where nothing else was done since. */
internal fun undo(
    connection: SQLiteConnection,
    undo: EditUndo,
) = undo.done.asReversed().forEach { done ->
    val still =
        done.photos.filter {
            val editing = readEditing(connection, it.asset)
            editing != null && editing.wanted.orNone().isLike(it.after.orNone())
        }
    insert(
        connection,
        Field.PHOTO_UNDO,
        value = false,
        name = done.command,
        assetIds = still.map { it.asset },
        edits = still.map { it.asset to it.before },
        // They go back whatever became of the edit since.
        namings =
            done.photos
                .singleOrNull()
                ?.names
                .orEmpty(),
        namingsOf = done.photos.first().asset,
    )
    apply(connection, still.map { it.asset })
}

/** Whether the queued [change] would overwrite what only a later app knows of an edit that came since. */
internal fun isOutdated(
    connection: SQLiteConnection,
    change: QueuedChange,
    rules: EditRules,
): Boolean =
    change.field in listOf(Field.PHOTO_EDIT, Field.PHOTO_STYLE) &&
        change.assetIds.any { id ->
            val now =
                connection.query("SELECT settings FROM edits WHERE asset_id = ?", id) { it.getText(0) }.firstOrNull()
            when {
                now == null -> false
                change.field == Field.PHOTO_STYLE -> !EditSettings.of(now).hasReadableLight
                else -> isOverwritten(connection, change.id, id, now, rules)
            }
        }

private fun isOverwritten(
    connection: SQLiteConnection,
    change: Long,
    asset: String,
    now: String,
    rules: EditRules,
): Boolean {
    val unknown = rules.unknownOf(now)?.let(Json::parseToJsonElement) ?: return false
    val spared =
        connection.query(
            "SELECT settings, replaces FROM change_edits WHERE change_id = ? AND asset_id = ?",
            change,
            asset,
        ) { row ->
            // The edit itself may have arrived without an answer.
            val own = row.textOrNull(0)?.let(rules::unknownOf)
            listOfNotNull(own?.let(Json::parseToJsonElement)) +
                row.textOrNull(1)?.let { Json.parseToJsonElement(it).jsonArray }.orEmpty()
        }
    return unknown !in spared.flatten()
}

/** The settings the queued [change] of one photo gives it; null for one that is not about that. */
internal fun editOf(
    connection: SQLiteConnection,
    change: Long,
): EditSettings? =
    connection
        .query("SELECT settings FROM change_edits WHERE change_id = ? LIMIT 1", change) { it.textOrNull(0) }
        .firstOrNull()
        ?.let(EditSettings::of)

/** The steps that go with the queued [change], if any. */
internal fun stepsOf(
    connection: SQLiteConnection,
    change: Long,
): String? =
    connection.query("SELECT steps FROM change_edits WHERE change_id = ?", change) { it.textOrNull(0) }.firstOrNull()

/** Has the queued [change] go without its steps. */
internal fun dropSteps(
    connection: SQLiteConnection,
    change: Long,
): Unit = connection.run("UPDATE change_edits SET steps = NULL WHERE change_id = ?", change)

/** [steps] whose last one is the edit itself, by which the server knows that they belong to it. */
private fun endingWith(
    steps: String,
    edit: JsonObject,
    style: JsonElement?,
): JsonArray {
    val told = Json.parseToJsonElement(steps).jsonArray
    val name = (told.lastOrNull() as? JsonObject)?.get("name")
    val last =
        buildJsonObject {
            put("edit", edit)
            style?.let { put("style", it) }
            name?.let { put("name", it) }
        }
    return JsonArray(told.dropLast(1) + last)
}

/** The queued edit as the command `POST /api/commands` takes. */
internal fun QueuedChange.editCommand(): JsonObject =
    buildJsonObject {
        when (field) {
            Field.PHOTO_EDIT -> {
                put("type", "setPhotoEdit")
                put("assetId", assetIds.single())
                val (settings, style) = edit.orNone().toSend
                put("edit", settings)
                style?.let { put("style", it) }
                steps?.let { put("steps", endingWith(it, settings, style)) }
                namesToKeep()?.let { put("keep", it) }
            }

            Field.PHOTO_STYLE -> {
                put("type", "adjustPhotos")
                putJsonArray("assetIds") { assetIds.forEach { add(it) } }
                Json.parseToJsonElement(checkNotNull(style)).jsonObject.forEach { (field, value) -> put(field, value) }
            }

            Field.PHOTO_UNDO -> {
                put("type", "undoPhotoEdit")
                put("commandId", name)
            }

            else -> {
                put("type", if (field == Field.PHOTO_TURN) "turnPhotos" else "resetPhotoEdit")
                putJsonArray("assetIds") { assetIds.forEach { add(it) } }
                quarterTurns?.let { put("quarterTurns", it) }
            }
        }
    }

/** How the server is told that there is none of something. */
private val NONE = setOf(JsonObject(emptyMap()), JsonArray(emptyList()), JsonPrimitive(0))

/** This command for a server of this [level], without the word that there is none of what it does not know. */
internal fun JsonObject.knownTo(level: Int): JsonObject {
    val unknown =
        mapOf(
            EditSettings.PERSPECTIVE to PERSPECTIVE_SINCE,
            EditSettings.MASKS to MASKS_SINCE,
            EditSettings.SPOTS to RETOUCH_SINCE,
            EditSettings.EYES to EYES_SINCE,
            EditSettings.RAW to RAW_SINCE,
        ).filterValues { it > level }
            .keys

    fun plain(holder: JsonObject): JsonObject {
        val edit = holder.getValue("edit").jsonObject
        val gone = unknown.filter { edit[it] in NONE }
        return if (gone.isEmpty()) holder else JsonObject(holder + ("edit" to JsonObject(edit - gone.toSet())))
    }
    val told = plain(if (level < VERSIONS_SINCE) JsonObject(this - "keep") else this)
    val steps = this["steps"]?.jsonArray?.map { plain(it.jsonObject) } ?: return told
    return JsonObject(told + ("steps" to JsonArray(steps)))
}
