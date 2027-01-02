package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.execSQL
import elea.core.ApiException
import elea.core.VideoTrim
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

/** What a change sets: something of assets, of an album or of a person, or what assets and faces belong to. */
internal enum class Field(
    val text: String,
    /** What an asset shows of it, in SQL. */
    val shown: String = text,
) {
    FAVOURITE("favourite"),
    ARCHIVED("archived"),
    TRASHED("trashed"),

    /** Whether the user hides them from themselves. One that ends that has the change's name as the id of its command. */
    HIDDEN("hidden", "(trashed = $AS_HIDDEN)"),

    /** Whether it is in the shared library instead of the personal one. */
    SHARED("shared", "(library_id = (SELECT id FROM libraries WHERE kind = 'shared'))"),

    /** Whether a RAW pair shows its RAW. */
    DISPLAY("display", "coalesce(${queued("display")}, assets.display = 'raw')"),

    /** Whether it is the key photo of its stack. */
    STACK_KEY(
        "stack_key",
        """
        (assets.id IS coalesce(
            (SELECT asset_id FROM ($PICKED_KEYS) WHERE stack_id = assets.stack_id),
            (SELECT key_asset_id FROM stacks WHERE stacks.id = assets.stack_id)))
        """,
    ),

    /** Whether it has a caption, which is the change's name. */
    CAPTION("caption"),

    /** Whether it has stars, whose number is the change's name, which is 0 for none. */
    RATING("rating"),

    /** Whether a keyword belongs to assets, which is the change's name. */
    KEYWORD("keyword"),

    /** Whether there is an album at all. */
    ALBUM("album"),
    ALBUM_NAME("album_name"),
    ALBUM_ENTRY("album_entry"),

    /** Whether the asset of the change stands for the album; else the server picks one. */
    ALBUM_COVER("album_cover"),

    /** Whether there is a person at all, whom some faces are given to. */
    PERSON("person"),
    PERSON_NAME("person_name"),
    PERSON_HIDDEN("person_hidden"),

    /** Whether a face stands for the person, whose id is the change's name. */
    PERSON_COVER("person_cover"),

    /** Whether faces are the person's. */
    PERSON_FACES("person_faces"),

    /** Whether there is a face at all in the picture of its asset. */
    FACE("face"),

    /** Where a face is. */
    FACE_PLACE("face_place"),

    /** Whether the command still holds whose id is the change's name. */
    PEOPLE_UNDO("people_undo"),

    /** Whether photos show the [PhotoContent] whose key is the change's name. */
    CONTENT("content"),

    /** One capture time for all, a shift of each, or another offset from UTC. */
    CAPTURE_TIME("capture_time"),
    CAPTURE_SHIFT("capture_shift"),
    CAPTURE_OFFSET("capture_offset"),

    /** Whether they were taken somewhere. */
    LOCATION("location"),

    /** Whether the correction still holds whose command has the change's name as its id. */
    CAPTURE_UNDO("capture_undo"),
    LOCATION_UNDO("location_undo"),

    /** Other settings of the edit of a photo, further turns of photos, and none any more. */
    PHOTO_EDIT("photo_edit"),
    PHOTO_TURN("photo_turn"),
    PHOTO_RESET("photo_reset"),

    /** A style on photos, or the light and colour of another. */
    PHOTO_STYLE("photo_style"),

    /** Whether the edit still holds whose command has the change's name as its id. */
    PHOTO_UNDO("photo_undo"),

    /** A name for a state of a photo, another one for such a state, and none any more. */
    VERSION_KEPT("version_kept"),
    VERSION_RENAMED("version_renamed"),
    VERSION_DROPPED("version_dropped"),

    /** The part a video shows, and that all of it does again. */
    VIDEO_TRIM("video_trim"),
    VIDEO_UNTRIM("video_untrim"),

    /** Whether the trim still holds whose command has the change's name as its id. */
    VIDEO_TRIM_UNDO("video_trim_undo"),

    /** Whether something is pinned, and that it has another place among the pins. The change's name says what and where. */
    PIN("pin"),
    PIN_MOVE("pin_move"),

    /** What a trip is called, if anything, and whether it is hidden. The change's name says which and what. */
    TRIP_NAME("trip_name"),
    TRIP_HIDDEN("trip_hidden"),
    ;

    val isOfPeople: Boolean
        get() =
            this in
                setOf(PERSON, PERSON_NAME, PERSON_HIDDEN, PERSON_COVER, PERSON_FACES, FACE, FACE_PLACE, PEOPLE_UNDO)

    /** Whether it is about when or where assets were taken. */
    val isOfCorrections: Boolean
        get() = this in setOf(CAPTURE_TIME, CAPTURE_SHIFT, CAPTURE_OFFSET, LOCATION, CAPTURE_UNDO, LOCATION_UNDO)

    /** Whether it is about how photos are shown. */
    val isOfEdits: Boolean get() = this in setOf(PHOTO_EDIT, PHOTO_TURN, PHOTO_RESET, PHOTO_STYLE, PHOTO_UNDO)

    /** Whether it takes the place of what the edits of its photos were before. */
    val overwritesEdits: Boolean get() = this == PHOTO_EDIT || this == PHOTO_STYLE

    /** Whether it is about the versions of a photo alone. */
    val isOfVersions: Boolean get() = this in setOf(VERSION_KEPT, VERSION_RENAMED, VERSION_DROPPED)

    /** Whether it is about which part of a video shows. */
    val isOfTrims: Boolean get() = this in setOf(VIDEO_TRIM, VIDEO_UNTRIM, VIDEO_TRIM_UNDO)

    val isOfPins: Boolean get() = this == PIN || this == PIN_MOVE

    val isOfTrips: Boolean get() = this == TRIP_NAME || this == TRIP_HIDDEN
}

/**
 * What the last queued change of a [field] sets for the asset of the table `assets`; null without one. Those of a field
 * that is about several things have the [name] of the one.
 */
internal fun queued(
    field: String,
    name: String? = null,
) = """
    (SELECT c.value FROM change_assets a JOIN changes c ON c.id = a.change_id
     WHERE a.asset_id = assets.id AND c.field = '$field' ${name?.let { "AND c.name = '$it'" }.orEmpty()}
     ORDER BY c.id DESC LIMIT 1)
    """

/** What a user does to assets: [field] of each becomes [value]. */
public enum class Change(
    internal val field: Field,
    internal val value: Boolean,
) {
    FAVOURITE(Field.FAVOURITE, true),
    UNFAVOURITE(Field.FAVOURITE, false),
    ARCHIVE(Field.ARCHIVED, true),
    UNARCHIVE(Field.ARCHIVED, false),
    TRASH(Field.TRASHED, true),
    RESTORE(Field.TRASHED, false),

    /** Moves them from the personal library to the shared one. */
    SHARE(Field.SHARED, true),

    /** Moves them back, which only who added them can. */
    UNSHARE(Field.SHARED, false),

    /** Shows the RAW of pairs, or the processed photo next to it. */
    SHOW_RAW(Field.DISPLAY, true),
    SHOW_PROCESSED(Field.DISPLAY, false),

    /** Has each stand for its stack. */
    MAKE_KEY_PHOTO(Field.STACK_KEY, true),
}

/** What a user does to the one of their albums with the id [album]. Names have 1 to 100 characters. */
public sealed class AlbumChange(
    internal val field: Field,
    internal val value: Boolean,
) {
    public abstract val album: String

    /** Makes an album, whose id comes from here, so that it can be filled before the server knows it. */
    public class Create(
        public val name: String,
    ) : AlbumChange(Field.ALBUM, true) {
        override val album: String = newId()
    }

    public class Rename(
        override val album: String,
        public val name: String,
    ) : AlbumChange(Field.ALBUM_NAME, true)

    /** Deletes the album; what is in it stays in the library. */
    public class Delete(
        override val album: String,
    ) : AlbumChange(Field.ALBUM, false)

    /** Changes whether the assets with these [keys] are in the album. */
    public sealed class Entries(
        override val album: String,
        public val keys: LongArray,
        value: Boolean,
    ) : AlbumChange(Field.ALBUM_ENTRY, value)

    public class Add(
        album: String,
        keys: LongArray,
    ) : Entries(album, keys, value = true)

    public class Remove(
        album: String,
        keys: LongArray,
    ) : Entries(album, keys, value = false)

    /** Has the asset with this [key], which is in it, stand for the user's own album; null for the one that would. */
    public class Cover(
        override val album: String,
        public val key: Long?,
    ) : AlbumChange(Field.ALBUM_COVER, key != null)
}

@OptIn(ExperimentalUuidApi::class)
internal fun newId() = Uuid.generateV7().toString()

/** A change the server refused for good, or the phone could not keep. Its effect is undone. */
@Serializable
public data class RefusedChange(
    /** The server's code for the reason; null when the phone could not keep the change. */
    public val code: String?,
    /** The assets the change does without while the others of it go on. */
    public val leftOut: LeftOut? = null,
    /** Whether it was an edit made in the editor. */
    public val isEdit: Boolean = false,
)

@Serializable
public data class LeftOut(
    /** The album they were on their way into; null for any other change. */
    val album: String?,
    val count: Int,
)

/** The assets cannot be changed as asked, for the reason with the server's [code]. */
internal class Impossible(
    val code: String,
) : Exception(code)

/** What `POST /api/commands` answers. */
@Serializable
internal class CommandResult(
    /** What is told as of this number has what the command did; missing from an older server. */
    val seq: Long? = null,
    /** Why an edit was saved without keeping it under the name that came with it. */
    val versionRefused: String? = null,
)

/** A change that waits for the server. */
internal class QueuedChange(
    val id: Long,
    /** Made with the change, so that every retry, also after a crash, carries the same and is applied once. */
    val commandId: String,
    val field: Field,
    val value: Boolean,
    val album: String?,
    val name: String?,
    val assetIds: List<String>,
    val person: String? = null,
    /** The person whose faces in the assets it is about; null when it is about [faceIds]. */
    val photosOf: String? = null,
    val faceIds: List<String> = emptyList(),
    val correction: Correction? = null,
    val place: QueuedPlace? = null,
    val quarterTurns: Int? = null,
    /** The settings the one photo gets, null for those of its file, and the steps that led there. */
    val edit: EditSettings? = null,
    val steps: String? = null,
    /** What is laid on photos, as `adjustPhotos` takes it. */
    val style: String? = null,
    /** The part a video is to show. */
    val trim: VideoTrim? = null,
    /** What it does to the names of states of the photo. */
    val namings: List<Naming> = emptyList(),
) {
    /** Whether the server hears of names with it. It knows itself which of them an undo takes back. */
    val tellsNames: Boolean get() = namings.isNotEmpty() && this.field != Field.PHOTO_UNDO

    /** The change as `POST /api/assets/move` takes it. It has no id, since what is there already just stays. */
    fun move(): JsonObject =
        buildJsonObject {
            put("target", (if (value) Scope.SHARED else Scope.PERSONAL).key)
            putJsonArray("assetIds") { assetIds.forEach { add(it) } }
        }

    /** Any other change as the command `POST /api/commands` takes. */
    fun command(): JsonObject =
        when {
            field.isOfPeople -> peopleCommand()
            field.isOfCorrections -> correctionCommand()
            field.isOfEdits -> editCommand()
            field.isOfVersions -> versionCommand()
            field.isOfTrims -> trimCommand()
            field.isOfPins -> pinCommand()
            field.isOfTrips -> tripCommand()
            else -> assetCommand()
        }

    private fun assetCommand() =
        buildJsonObject {
            put("type", type)
            if (field == Field.FAVOURITE || field == Field.ARCHIVED) put(field.text, value)
            if (field == Field.DISPLAY) put("display", if (value) "raw" else "processed")
            album?.let { put("albumId", it) }
            if (field == Field.HIDDEN && !value) {
                put("commandId", name)
                return@buildJsonObject
            }
            when (field) {
                Field.CAPTION -> {
                    put("caption", name)
                }

                Field.CONTENT -> {
                    put("content", name)
                    put("belongs", value)
                }

                Field.RATING -> {
                    put("rating", if (value) checkNotNull(name).toInt() else null)
                }

                Field.KEYWORD -> {
                    putJsonArray(if (value) "add" else "remove") { add(name) }
                }

                else -> {
                    name?.let { put("name", it) }
                }
            }
            if (field.takesOne) {
                // Without one it is about no asset, as an album whose cover the server picks.
                assetIds.singleOrNull()?.let { put("assetId", it) }
            } else if (assetIds.isNotEmpty()) {
                putJsonArray("assetIds") { assetIds.forEach { add(it) } }
            }
        }

    private val type: String
        get() =
            when (this.field) {
                Field.FAVOURITE -> "setFavourite"
                Field.ARCHIVED -> "setArchived"
                Field.TRASHED -> if (value) "trash" else "restore"
                Field.HIDDEN -> if (value) "hide" else "undoHide"
                Field.ALBUM -> if (value) "createAlbum" else "deleteAlbum"
                Field.ALBUM_NAME -> "renameAlbum"
                Field.ALBUM_ENTRY -> if (value) "addToAlbum" else "removeFromAlbum"
                Field.ALBUM_COVER -> "setAlbumCover"
                Field.DISPLAY -> "setDisplay"
                Field.STACK_KEY -> "setStackKey"
                Field.CAPTION -> "setCaption"
                Field.CONTENT -> "setContent"
                Field.RATING -> "setRating"
                Field.KEYWORD -> "changeKeywords"
                else -> error("not a command about assets or albums")
            }
}

/** What `trashed` is of an asset whose hiding the sync has yet to bring: neither shown nor in the trash. */
internal const val AS_HIDDEN = 2

/** The most assets the server takes in one command. */
internal const val MAX_COMMAND_ASSETS = 1000

/** Whether its command is for one asset only. */
private val Field.takesOne: Boolean
    get() = this == Field.STACK_KEY || this == Field.CAPTION || this == Field.ALBUM_COVER

/** The changes on their way to the server, in the order they were made. */
internal class Changes(
    private val database: Database,
    private val rules: EditRules,
) {
    private var syncs = 0L

    init {
        // Syncs are counted anew by each process, and the first one reflects whatever was sent before it.
        database.write { it.execSQL("UPDATE changes SET sent_before_sync = 1 WHERE sent_before_sync IS NOT NULL") }
    }

    /** Numbers a sync or a reading of an album that begins now; it brings every change the server took before. */
    @Synchronized
    fun beginSync(): Long = ++syncs

    /**
     * Shows [change] on the assets with these keys and queues it for the server, all or none. Assets that are so
     * already or left the library are left out, since the server refuses to restore what is not in the trash.
     * Says whether anything changed; fails with [Impossible] when they are to move and one of them cannot.
     */
    fun enqueue(
        change: Change,
        keys: LongArray,
    ): Boolean =
        database.write { connection ->
            if (change.field == Field.SHARED) checkMovable(connection, change, keys)
            val ids =
                connection.prepare("SELECT id FROM assets WHERE key = ? AND ${change.field.shown} <> ?").use { find ->
                    keys.distinct().mapNotNull { key ->
                        find.reset()
                        if (find.bind(key, change.value).step()) find.getText(0) else null
                    }
                }
            ids.chunked(if (change.field.takesOne) 1 else MAX_COMMAND_ASSETS).forEach {
                insert(connection, change.field, change.value, assetIds = it)
            }
            apply(connection, ids)
            ids.isNotEmpty()
        }

    /**
     * Gives the asset with this [key] another [caption], or none if that is null, and queues that for the server. Says
     * whether it changed anything.
     */
    fun caption(
        key: Long,
        caption: String?,
    ): Boolean =
        database.write { connection ->
            val sql = "SELECT assets.id FROM assets $WITH_CAPTION WHERE assets.key = ? AND $CAPTION IS NOT ?"
            val ids = connection.query(sql, key, caption) { it.getText(0) }
            if (ids.isNotEmpty()) insert(connection, Field.CAPTION, caption != null, name = caption, assetIds = ids)
            ids.isNotEmpty()
        }

    /** Gives the asset with this [key] so many [stars] and queues that, see [elea.store.rate]. */
    fun rate(
        key: Long,
        stars: Int?,
    ): Boolean = database.write { rate(it, key, stars) }

    /** Gives the asset with this [key] a [keyword] or takes it away and queues that, see [elea.store.label]. */
    fun label(
        key: Long,
        keyword: String,
        belongs: Boolean,
    ): Boolean = database.write { label(it, key, keyword, belongs) }

    /** Makes a [change] of stars and keywords to the assets with these [keys] and queues it, see [elea.store.relabel]. */
    fun relabel(
        change: LabelChange,
        keys: LongArray,
    ): LabelUndo? = database.write { relabel(it, change, keys) }

    /** Takes such a change back. */
    fun enqueue(undo: LabelUndo): LabelsRestored = database.write { undo(it, undo) }

    /** As the server will: only with a shared library, not from the trash, and back only by who added them. */
    private fun checkMovable(
        connection: SQLiteConnection,
        change: Change,
        keys: LongArray,
    ) {
        if (sharedLibrary(connection) == null) throw Impossible("shared_library_not_found")
        val stays = if (change.value) "trashed = 1" else "(trashed = 1 OR contributor_id IS NOT ($OWNER))"
        connection
            .prepare("SELECT 1 FROM assets WHERE key = ? AND ${change.field.shown} <> ? AND $stays")
            .use { find ->
                keys.forEach { key ->
                    find.reset()
                    if (find.bind(key, change.value).step()) throw Impossible("move_forbidden")
                }
            }
    }

    /**
     * Shows [changes] to albums and queues them for the server, all or none. What changes nothing is left out: an album
     * that is gone, the name it has already, assets that are in it already or in the trash. Says whether anything
     * changed.
     */
    fun enqueue(changes: List<AlbumChange>): Boolean =
        database.write { connection -> changes.map { enqueue(connection, it) }.any { it } }

    private fun enqueue(
        connection: SQLiteConnection,
        change: AlbumChange,
    ): Boolean {
        val name = readAlbumName(connection, change.album)
        if (name == null && change !is AlbumChange.Create) return false

        fun insert(
            name: String? = null,
            ids: List<String> = emptyList(),
        ) = insert(connection, change.field, change.value, name, ids, change.album)

        when (change) {
            is AlbumChange.Create -> {
                insert(change.name)
            }

            is AlbumChange.Rename -> {
                if (change.name == name) return false
                insert(change.name)
            }

            is AlbumChange.Delete -> {
                insert()
            }

            is AlbumChange.Entries -> {
                val ids = affected(connection, change)
                ids.chunked(MAX_COMMAND_ASSETS).forEach { insert(ids = it) }
                return ids.isNotEmpty()
            }

            is AlbumChange.Cover -> {
                val chosen = change.key?.let { entryId(connection, change.album, it) ?: return false }
                if (chosen == chosenCover(connection, change.album)) return false
                insert(ids = listOfNotNull(chosen))
            }
        }
        return true
    }

    /** Shows a [change] of the pins and queues it for the server; says whether it changes anything. */
    fun enqueue(change: PinChange): Boolean = database.write { enqueue(it, change) }

    /** Shows a [change] of a trip and queues it for the server; says whether it changes anything. */
    fun enqueue(change: TripChange): Boolean = database.write { enqueue(it, change) }

    /** Keeps in which [order] this phone shows the [album], about which the server hears nothing. */
    fun setOrder(
        album: String,
        order: AlbumOrder,
    ) = database.write { keepOrder(it, album, order) }

    /** The assets that [change] puts into its album or takes out of it. */
    private fun affected(
        connection: SQLiteConnection,
        change: AlbumChange.Entries,
    ): List<String> {
        val within = connection.query(entryIds("?1"), change.album) { it.getText(0) }.toHashSet()
        val condition = if (change.value) "AND trashed = 0" else ""
        val own =
            connection.prepare("SELECT id FROM assets WHERE key = ? $condition").use { find ->
                change.keys.distinct().mapNotNull { key ->
                    find.reset()
                    if (find.bind(key).step()) find.getText(0).takeIf { (it in within) != change.value } else null
                }
            }
        if (change.value) return own
        // What somebody shows the user through this album they can take out of it, too, but not put anywhere.
        val shared =
            change.keys.distinct().mapNotNull { albumPicture(connection, it)?.takeIf { it.album == change.album } }
        if (shared.isEmpty()) return own
        val seen = seenThroughIds(connection, change.album).toHashSet()
        return own + shared.map(AlbumPicture::asset).filter { it in seen }
    }

    /** Shows [change] of people and queues it for the server; null when it changes nothing, else what takes it back. */
    fun enqueue(change: PersonChange): PeopleUndo? = database.write { enqueue(it, change) }

    /** Shows [change] of a face and queues it, see [elea.store.enqueue]. */
    fun enqueue(change: FaceChange): PeopleUndo? = database.write { enqueue(it, change) }

    /** Takes a change of people back; says whether that changed anything. */
    fun enqueue(undo: PeopleUndo): Boolean = database.write { undo(it, undo) }

    /** Shows a [correction] of the assets with these [keys] and queues it for the server, see [elea.store.enqueue]. */
    fun enqueue(
        correction: Correction,
        keys: LongArray,
        now: Long = System.currentTimeMillis(),
    ): CorrectionUndo? = database.write { enqueue(it, correction, keys, now) }

    /** Shows that the photos with these [keys] do not show [content] and queues it, see [elea.store.deny]. */
    fun deny(
        content: PhotoContent,
        keys: LongArray,
    ): ContentUndo? = database.write { deny(it, content, keys) }

    /** Shows what the photo with this [key] shows and queues it, see [elea.store.recognise]. */
    fun recognise(
        key: Long,
        shows: Set<PhotoContent>,
    ): ContentUndo? = database.write { recognise(it, key, shows) }

    /** Takes back what was said of what photos show. */
    fun enqueue(undo: ContentUndo): Boolean = database.write { undo(it, undo) }

    /** Takes corrections back. */
    fun enqueue(undo: CorrectionUndo) = database.write { undo(it, undo) }

    /** Shows a [change] of how the photos with these [keys] look and queues it, see [elea.store.enqueue]. */
    fun enqueue(
        change: EditChange,
        keys: LongArray,
    ): EditUndo? = database.write { enqueue(it, change, keys, rules) }

    /** Makes a [change] to the versions of the photo with this [key] and queues it, see [elea.store.enqueue]. */
    fun enqueue(
        change: VersionChange,
        key: Long,
    ): Boolean = database.write { enqueue(it, change, key, rules::isSame) }

    /** Shows [photos] with a [style] and queues that, see [elea.store.restyle]. */
    fun restyle(
        photos: List<Restyled>,
        style: String,
    ): Restyling = database.write { restyle(it, photos, style) }

    /** Takes edits back. */
    fun enqueue(undo: EditUndo) = database.write { undo(it, undo) }

    /** Shows only a [part] of the video with this [key] and queues that, see [elea.store.trim]. */
    fun trim(
        key: Long,
        part: VideoTrim,
    ): TrimUndo? = database.write { trim(it, key, part) }

    /** Takes a trim back. */
    fun enqueue(undo: TrimUndo) = database.write { undo(it, undo) }

    /** Hides the assets with these [keys] from the user and queues that, see [elea.store.hide]. */
    fun hide(keys: LongArray): Hiding? = database.write { hide(it, keys) }

    /** Takes hiding back. */
    fun enqueue(undo: Hiding) = database.write { undo(it, undo) }

    /** The oldest change the server does not have. */
    fun next(): QueuedChange? =
        database.look { connection ->
            connection
                .query(
                    """
                    SELECT c.id, command_id, field, value, album_id, name, person_id, photos_of, quarter_turns, style,
                        $CORRECTION_COLUMNS
                    FROM changes c $WITH_CORRECTION
                    WHERE sent_before_sync IS NULL ORDER BY c.id LIMIT 1
                    """,
                ) { row ->
                    val id = row.getLong(0)
                    val field = fieldOf(row.getText(2))
                    QueuedChange(
                        id = id,
                        commandId = row.getText(1),
                        field = field,
                        value = row.getLong(3) == 1L,
                        album = row.textOrNull(4),
                        name = row.textOrNull(5),
                        assetIds = assetsOf(connection, id),
                        person = row.textOrNull(6),
                        photosOf = row.textOrNull(7),
                        faceIds = facesOf(connection, id),
                        correction = correctionOf(row, 10),
                        place = placeOf(connection, id),
                        quarterTurns = row.intOrNull(8),
                        edit = if (field == Field.PHOTO_EDIT) editOf(connection, id) else null,
                        steps = if (field == Field.PHOTO_EDIT) stepsOf(connection, id) else null,
                        style = row.textOrNull(9),
                        trim = if (field == Field.VIDEO_TRIM) trimOf(connection, id) else null,
                        namings = namingsOf(connection, id),
                    )
                }.firstOrNull()
        }

    /** As [elea.store.isOutdated]. */
    fun isOutdated(change: QueuedChange): Boolean = database.look { isOutdated(it, change, rules) }

    /** How many changes the server does not have yet. */
    fun waiting(): Int = database.look(::countWaiting)

    /**
     * The server took the change. It stays on top of what the server sent until a sync that begins after this brings
     * it, so that a page on its way does not show the old state again. An older server does not say with which [seq].
     */
    @Synchronized
    fun sent(
        id: Long,
        seq: Long? = null,
    ) = database.write { connection ->
        countingEntries(connection, id, seq) { markSent(connection, id, seq) }
    }

    private fun markSent(
        connection: SQLiteConnection,
        id: Long,
        seq: Long?,
    ) = connection.run("UPDATE changes SET sent_before_sync = ?, seq = ? WHERE id = ?", syncs + 1, seq, id)

    /**
     * The server saved the edit of a [change] without its names, for the reason with this [code]. Says what to tell the
     * user, which is nothing once they have taken the edit back.
     */
    @Synchronized
    fun sentUnnamed(
        change: QueuedChange,
        code: String,
        seq: Long?,
    ): RefusedChange? =
        database.write { connection ->
            markSent(connection, change.id, seq)
            connection.run("DELETE FROM change_versions WHERE change_id = ?", change.id)
            if (undosOf(connection, listOf(change.id)).isEmpty()) RefusedChange(code) else null
        }

    /**
     * Undoes a [change] the server refused with [code], and says what to tell the user, if anything. The changes after
     * it keep their effect, except those to an album or a person that is gone. When only the [refused] ones of its assets
     * are in the way, as they are gone, in the trash, not for the album or without the thumbnail a style is fitted by,
     * the change goes again without them. So does an edit without the steps that led to it, for they are not worth losing
     * it, unless the photo was changed elsewhere.
     */
    fun refused(
        change: QueuedChange,
        code: String,
        refused: List<String> = emptyList(),
    ): RefusedChange? {
        val left = change.assetIds - refused.toSet()
        // Trashing what is gone already is as good as done.
        val isWished = change.field == Field.TRASHED && change.value && code == ASSETS_NOT_FOUND
        if (change.isDoneAccordingTo(code) || (isWished && left.isEmpty())) {
            sent(change.id)
            return null
        }
        if (change.steps != null && !saysGone(code) && code != PICTURE_CHANGED) {
            database.write { dropSteps(it, change.id) }
            return null
        }
        return database.write { connection ->
            val leavesOut =
                (change.field == Field.ALBUM_ENTRY || saysGone(code) || code == PHOTOS_NOT_READY) &&
                    left.isNotEmpty() && left.size < change.assetIds.size
            // With all of them gone nothing is left to do. Only of those wanted back it matters that they do not come.
            val isSettled =
                code == ASSETS_NOT_FOUND && change.assetIds.isNotEmpty() && left.isEmpty() &&
                    change.field != Field.TRASHED
            // What became of an album the user deleted since, or of what they have taken back, no longer matters.
            val told =
                !isSettled && !isDeletedAfter(connection, change) &&
                    undosOf(connection, listOf(change.id)).isEmpty()
            val name = change.album?.let { readAlbumName(connection, it) }
            when {
                change.album != null && change.takesAllWith(code) -> {
                    drop(
                        connection,
                        connection.query("SELECT id FROM changes WHERE album_id = ?", change.album) { it.getLong(0) },
                    )
                }

                change.person != null && change.takesPersonWith(code) -> {
                    val sql = "SELECT id FROM changes WHERE person_id = ?1 OR photos_of = ?1"
                    dropRefused(connection, connection.query(sql, change.person) { it.getLong(0) })
                }

                change.field == Field.FACE && change.value -> {
                    dropRefused(
                        connection,
                        listOf(change.id) + dependentOn(connection, checkNotNull(change.place).face),
                    )
                }

                leavesOut -> {
                    listOf("change_assets", "change_edits", "change_trims").forEach { table ->
                        connection.prepare("DELETE FROM $table WHERE change_id = ? AND asset_id = ?").use { leave ->
                            refused.forEach { leave.again(change.id, it) }
                        }
                    }
                    // The next sync takes them away; until then they need not come back.
                    if (!isWished) apply(connection, refused)
                }

                else -> {
                    dropRefused(connection, listOf(change.id))
                }
            }
            val leftOut = LeftOut(name, change.assetIds.size - left.size)
            when {
                !told || (leavesOut && isWished) -> null
                leavesOut && (change.album == null || name != null) -> RefusedChange(code, leftOut)
                else -> RefusedChange(code, isEdit = change.field == Field.PHOTO_EDIT)
            }
        }
    }

    private fun isDeletedAfter(
        connection: SQLiteConnection,
        change: QueuedChange,
    ): Boolean =
        change.album != null &&
            connection
                .query(
                    "SELECT 1 FROM changes WHERE album_id = ? AND field = ? AND value = 0 AND id > ?",
                    change.album,
                    Field.ALBUM.text,
                    change.id,
                ) { }
                .isNotEmpty()
}

/**
 * What else is queued about a [face] the server did not add. Changes to other faces as well go on without it; a person
 * made only of it cannot be made either.
 */
private fun dependentOn(
    connection: SQLiteConnection,
    face: String,
): List<Long> {
    connection.run(
        """
        DELETE FROM change_faces WHERE face_id = ?1
            AND EXISTS (SELECT 1 FROM change_faces o WHERE o.change_id = change_faces.change_id AND o.face_id <> ?1)
        """,
        face,
    )
    return connection.query(
        """
        WITH about AS (
            SELECT change_id AS id FROM change_faces WHERE face_id = ?1
            UNION SELECT change_id FROM change_places WHERE face_id = ?1
            UNION SELECT id FROM changes WHERE field = '${Field.PERSON_COVER.text}' AND name = ?1)
        SELECT id FROM about UNION SELECT c.id FROM changes c WHERE c.person_id IN (
            SELECT m.person_id FROM changes m WHERE m.field = '${Field.PERSON.text}' AND m.id IN (SELECT id FROM about))
        """,
        face,
    ) { it.getLong(0) }
}

internal const val ASSETS_NOT_FOUND = "assets_not_found"

/** The photo looks different by now than the one a change was made for. */
private const val PICTURE_CHANGED = "picture_changed"

/** The server has no thumbnail of some photos yet to fit a style by. */
internal const val PHOTOS_NOT_READY = "photos_not_ready"

/** Somebody edited one of the photos while the server fitted a style to them, which it does anew if asked again. */
internal const val PHOTOS_CHANGED = "photos_changed"

/** Whether the server refuses only for assets that are gone, no longer the user's to see or in the trash. */
internal fun saysGone(code: String) = code == ASSETS_NOT_FOUND || code == "asset_trashed"

/** Whether no change to the album can succeed any more: there is none, or it could not be made. */
private fun QueuedChange.takesAllWith(code: String) = code == "album_not_found" || (field == Field.ALBUM && value)

/** Whether no change to the person can succeed any more. In photos it may be the other person who is gone. */
private fun QueuedChange.takesPersonWith(code: String) =
    field == Field.PERSON || (code == "person_not_found" && photosOf == null)

/**
 * Whether the server refuses because it is so already: someone else deleted the album or dropped the version too, it made the album, person or face
 * when the command first arrived and has forgotten that since, none of the photos shows the person any more, or somebody
 * else said that the face is none, too.
 */
private fun QueuedChange.isDoneAccordingTo(code: String) =
    when (field) {
        Field.ALBUM -> code == if (value) "album_exists" else "album_not_found"
        Field.PERSON -> code == "person_exists"
        Field.FACE -> code == if (value) "face_exists" else "faces_not_found"
        Field.PERSON_FACES -> !value && photosOf != null && code == "faces_not_found"
        Field.VERSION_DROPPED -> code == VERSION_NOT_FOUND
        else -> false
    }

/**
 * Queues a change and answers with the id of its command. The [faces] each come with the person they are after it, and the
 * photos of [edits] with the settings they have then, to which the [steps] led. The videos of [trims] come with the
 * part they show then, null for all. What becomes of names of states is in [namings], of the one asset or, when it is
 * about none, that with the id [namingsOf].
 */
internal fun insert(
    connection: SQLiteConnection,
    field: Field,
    value: Boolean,
    name: String? = null,
    assetIds: List<String> = emptyList(),
    album: String? = null,
    person: String? = null,
    photosOf: String? = null,
    faces: List<Pair<String, String?>> = emptyList(),
    correction: Correction? = null,
    places: List<QueuedPlace> = emptyList(),
    quarterTurns: Int? = null,
    edits: List<Pair<String, EditSettings?>> = emptyList(),
    replaces: Map<String, String> = emptyMap(),
    steps: String? = null,
    style: String? = null,
    trims: List<Pair<String, VideoTrim?>> = emptyList(),
    namings: List<Naming> = emptyList(),
    namingsOf: String? = assetIds.singleOrNull(),
): String {
    val command = newId()
    connection.run(
        """
        INSERT INTO changes
            (command_id, field, value, album_id, name, made_at, person_id, photos_of, quarter_turns, style)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        """,
        command,
        field.text,
        value,
        album,
        name,
        System.currentTimeMillis(),
        person,
        photosOf,
        quarterTurns,
        style,
    )
    val queued = connection.query("SELECT last_insert_rowid()") { it.getLong(0) }.single()
    correction?.let { describe(connection, queued, it) }
    connection.prepare("INSERT INTO change_assets (asset_id, change_id) VALUES (?, ?)").use { insert ->
        assetIds.forEach { insert.again(it, queued) }
    }
    connection.prepare("INSERT INTO change_faces (face_id, change_id, person_id) VALUES (?, ?, ?)").use { insert ->
        faces.forEach { (face, whose) -> insert.again(face, queued, whose) }
    }
    connection.prepare("INSERT INTO change_edits VALUES (?, ?, ?, ?, ?)").use { insert ->
        edits.forEach { (asset, settings) -> insert.again(asset, queued, settings?.text, steps, replaces[asset]) }
    }
    trims.forEach { (asset, part) ->
        connection.run("INSERT INTO change_trims VALUES (?, ?, ?, ?)", asset, queued, part?.startMs, part?.endMs)
    }
    if (namings.isNotEmpty()) {
        connection.run(
            "INSERT INTO change_versions VALUES (?, ?, ?)",
            queued,
            namingsOf,
            Json.encodeToString(namings),
        )
    }
    places.forEach { (face, area, geometry) ->
        connection.run(
            "INSERT INTO change_places VALUES (?, ?, ?, ?, ?, ?, ?)",
            face,
            queued,
            geometry,
            area?.left,
            area?.top,
            area?.width,
            area?.height,
        )
    }
    return command
}

internal fun countWaiting(connection: SQLiteConnection): Int =
    connection.query("SELECT count(*) FROM changes WHERE sent_before_sync IS NULL") { it.getLong(0).toInt() }.single()

private fun assetsOf(
    connection: SQLiteConnection,
    change: Long,
) = connection.query("SELECT asset_id FROM change_assets WHERE change_id = ?", change) { it.getText(0) }

private fun facesOf(
    connection: SQLiteConnection,
    change: Long,
) = connection.query("SELECT face_id FROM change_faces WHERE change_id = ?", change) { it.getText(0) }

/** The queued changes that take the [changes] back. */
private fun undosOf(
    connection: SQLiteConnection,
    changes: List<Long>,
) = connection.query(
    """
    SELECT u.id FROM changes u JOIN changes c ON c.command_id = u.name
    WHERE u.field IN (?, ?, ?, ?, ?, ?) AND c.id IN (SELECT value FROM json_each(?))
    """,
    Field.PEOPLE_UNDO.text,
    Field.CAPTURE_UNDO.text,
    Field.LOCATION_UNDO.text,
    Field.PHOTO_UNDO.text,
    Field.VIDEO_TRIM_UNDO.text,
    Field.HIDDEN.text,
    jsonOf(changes),
) { it.getLong(0) }

private fun drop(
    connection: SQLiteConnection,
    changes: List<Long>,
) {
    val assets = changes.flatMapTo(HashSet()) { assetsOf(connection, it) }
    val faces =
        changes.flatMapTo(HashSet()) { facesOf(connection, it) + listOfNotNull(placeOf(connection, it)?.face) }
    changes.forEach { connection.run("DELETE FROM changes WHERE id = ?", it) }
    apply(connection, assets)
    applyToFaces(connection, faces)
}

/** Drops [changes] the server refused, and what takes them back: there is nothing to undo. */
private fun dropRefused(
    connection: SQLiteConnection,
    changes: List<Long>,
) = drop(connection, changes + undosOf(connection, changes))

/**
 * What the server tells in a list of its own beside the sync, with the [condition] for a queued change to be about that.
 * Such a change shows on top until the list comes, however often a sync ends without it.
 */
internal enum class ToldList(
    val condition: String,
) {
    /** Of the albums it brings, the sync tells itself what they are called and whether they are there. */
    ALBUMS(
        """
        (field = '${Field.ALBUM_COVER.text}' OR field IN ('${Field.ALBUM.text}', '${Field.ALBUM_NAME.text}')
            AND album_id IN (
                SELECT l.id FROM online_albums l
                WHERE (l.role <> 'owner' OR l.smart = 1) AND l.id NOT IN (SELECT id FROM albums)))
        """,
    ),
    PINS("field IN ('${Field.PIN.text}', '${Field.PIN_MOVE.text}')"),
    TRIPS("field IN ('${Field.TRIP_NAME.text}', '${Field.TRIP_HIDDEN.text}')"),
    ;

    /**
     * Drops the changes about it that the server had when sync number [sync] began, which now brings the list. To be
     * called before that is kept. Says whether there were any.
     */
    fun letGo(
        connection: SQLiteConnection,
        sync: Long,
    ): Boolean =
        connection
            .query("DELETE FROM changes WHERE sent_before_sync <= ? AND $condition RETURNING 1", sync) {}
            .isNotEmpty()
}

/**
 * Drops the changes that sync number [sync] has brought, but for those a [ToldList] tells of; says what they set. What
 * is in an album beyond the sync comes with [readings] of it alone, which have the number of the last one by its id.
 */
internal fun forgetSent(
    connection: SQLiteConnection,
    sync: Long,
    readings: Map<String, Long>,
): List<Field> {
    class Sent(
        val id: Long,
        val field: Field,
        val album: String?,
        val beforeSync: Long,
    )
    val lists = ToldList.entries.joinToString(" OR ") { it.condition }
    val sent =
        connection.query(
            "SELECT id, field, album_id, sent_before_sync FROM changes WHERE sent_before_sync <= ? AND NOT ($lists)",
            sync,
        ) { Sent(it.getLong(0), fieldOf(it.getText(1)), it.textOrNull(2), it.getLong(3)) }
    val brought =
        sent.filter {
            it.field != Field.ALBUM_ENTRY || it.album == null || it.beforeSync <= (readings[it.album] ?: 0) ||
                !isBeyondSync(connection, it.album)
        }
    drop(connection, brought.map { it.id })
    return brought.map { it.field }
}

private fun fieldOf(text: String) = Field.entries.first { it.text == text }

/** Shows the assets on their way to another library where they belong now that the user's libraries changed. */
internal fun applyMoves(connection: SQLiteConnection) =
    apply(
        connection,
        connection.query(
            "SELECT DISTINCT asset_id FROM change_assets a JOIN changes c ON c.id = a.change_id WHERE c.field = ?",
            Field.SHARED.text,
        ) { it.getText(0) },
    )

internal fun apply(
    connection: SQLiteConnection,
    assets: Collection<String>,
) = Overlay(connection).use { overlay -> assets.forEach(overlay::apply) }

/** Joins `assets` with the last queued change of its caption, as `captioned`. */
internal const val WITH_CAPTION =
    """
    LEFT JOIN changes captioned ON captioned.id = (
        SELECT max(c.id) FROM change_assets a JOIN changes c ON c.id = a.change_id
        WHERE a.asset_id = assets.id AND c.field = 'caption')
    """

/** The caption of an asset [WITH_CAPTION]. */
internal const val CAPTION = "iif(captioned.id IS NULL, assets.caption, captioned.name)"

/** Shows an asset as the server has it with the queued changes on top, the latest of each field kept in a column. */
internal class Overlay(
    connection: SQLiteConnection,
) : AutoCloseable {
    private val corrections = CorrectionOverlay(connection)
    private val edits = EditOverlay(connection)
    private val keywords = KeywordOverlay(connection)
    private val statement =
        connection.prepare(
            "UPDATE assets SET " +
                listOf(Field.FAVOURITE, Field.ARCHIVED).joinToString {
                    "${it.text} = coalesce(${queued(it.text)}, server_${it.text})"
                } +
                """
                , trashed = CASE ${queued(Field.HIDDEN.text)} WHEN 1 THEN $AS_HIDDEN
                    ELSE coalesce(${queued(Field.TRASHED.text)}, server_trashed) END
                , library_id = coalesce(
                    (SELECT id FROM libraries
                     WHERE kind = CASE ${queued(Field.SHARED.text)} WHEN 1 THEN 'shared' WHEN 0 THEN 'personal' END),
                    server_library_id),
                    traits = $SHOWN_TRAITS, rating = $SHOWN_RATING, keywords = server_keywords,
                    duration_ms = $SHOWN_LENGTH
                WHERE id = ?
                """,
        )

    /** The server has just said anew what the asset is, which [isEdited] or not, and its files. */
    fun arrived(
        assetId: String,
        isEdited: Boolean,
    ) {
        corrections.arrived(assetId)
        show(assetId)
        edits.arrived(assetId, isEdited)
    }

    fun apply(assetId: String) {
        show(assetId)
        edits.apply(assetId)
    }

    private fun show(assetId: String) {
        statement.again(assetId)
        keywords.apply(assetId)
        corrections.apply(assetId)
    }

    override fun close() {
        statement.close()
        corrections.close()
        edits.close()
        keywords.close()
    }
}

/** Whether the server can take the change later as it is; anything else it refused for good. */
internal fun ApiException.passes(): Boolean =
    when (this) {
        is ApiException.Unreachable -> true

        is ApiException.Refused -> status >= 500 || status == 429 || code in setOf("unauthenticated", PHOTOS_CHANGED)

        // Not an answer of an Elea server but, say, of a hotel's Wi-Fi, so it says nothing about the change.
        is ApiException.Unexpected -> true
    }
