package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement
import elea.core.Area
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/** Who a face shows: somebody there is, or somebody new. */
public sealed interface Whose {
    public class Of(
        public val person: String,
    ) : Whose

    public class New(
        public val name: String,
    ) : Whose
}

/**
 * What a user does to the frame of a face. A place is in the picture the photo shows, which is its file or the one the
 * server drew of an edit, by the id of that `rendering`: in another one it would be around something else.
 */
public sealed class FaceChange {
    /** Marks a face in the photo with the key [photo] that nobody found, and says [whose] it is, if anybody knows. */
    public class Add(
        public val photo: Long,
        public val place: Area,
        public val rendering: String?,
        public val whose: Whose?,
    ) : FaceChange()

    /** Moves the frame a user drew of the [face] with this key. */
    public class Move(
        public val face: Long,
        public val place: Area,
        public val rendering: String?,
    ) : FaceChange()

    /** Says that the [face] with this key is none. */
    public class Dismiss(
        public val face: Long,
    ) : FaceChange()
}

/** The shortest side of a frame the server takes. */
public const val LEAST_FACE_SIDE: Double = 0.005

/** From how much overlap on the server takes two places for that of one face. */
private const val SAME_FACE = 0.5

/** Where the app has to cut a face out of the photo with the key [photo] itself. */
public data class CutOut(
    val photo: Long,
    val place: Area,
)

/** Where a [face] is after a queued change, in the picture [rendering]; nowhere without an [area]. */
internal data class QueuedPlace(
    val face: String,
    val area: Area?,
    val rendering: String?,
)

/** A face before and after a change of its place, either null when there was or is none. */
internal class Placed(
    val face: String,
    val asset: String,
    val rendering: String?,
    val before: Area?,
    val after: Area?,
    val drawn: Boolean,
)

/** Whether the last queued change takes the [face] with this id away, all in SQL. */
internal fun isGone(face: String): String =
    """
    ifnull((SELECT q."left" IS NULL FROM change_places q WHERE q.face_id = $face ORDER BY q.change_id DESC LIMIT 1), 0)
    """

/** The generation of a face that only this phone knows. */
internal const val ONLY_HERE = -1L

/**
 * Shows [change] and queues it for the server; null when it changes nothing, else what takes it back. Fails with
 * [Impossible] when the photo shows another picture by now or has a face there already.
 */
internal fun enqueue(
    connection: SQLiteConnection,
    change: FaceChange,
): PeopleUndo? =
    when (change) {
        is FaceChange.Add -> add(connection, change)
        is FaceChange.Move -> move(connection, change)
        is FaceChange.Dismiss -> dismiss(connection, change)
    }

private fun add(
    connection: SQLiteConnection,
    change: FaceChange.Add,
): PeopleUndo? {
    val asset =
        connection.query("SELECT id FROM assets WHERE key = ?", change.photo) { it.getText(0) }.firstOrNull()
            ?: return null
    checkPicture(connection, asset, change.rendering)
    val face = newId()
    checkFree(connection, asset, face, change.place)
    val placed = Placed(face, asset, change.rendering, before = null, after = change.place, drawn = true)
    put(connection, placed, change.place)
    val command =
        insert(connection, Field.FACE, value = true, assetIds = listOf(asset), places = listOf(placed.queued()))
    val added = PeopleUndo.Done(command, before = listOf(face to null), placed = placed)
    applyToFaces(connection, listOf(face))
    val key = connection.query("SELECT key FROM faces WHERE id = ?", face) { it.getLong(0) }.single()
    val faces = Faces.Of(longArrayOf(key))
    val named =
        when (val whose = change.whose) {
            is Whose.Of -> enqueue(connection, PersonChange.Assign(whose.person, faces))
            is Whose.New -> enqueue(connection, PersonChange.Create(faces, whose.name))
            null -> null
        }
    return PeopleUndo(PeopleUndo.Means.Commands(listOf(added) + named?.commands.orEmpty()))
}

private fun move(
    connection: SQLiteConnection,
    change: FaceChange.Move,
): PeopleUndo? {
    val face = readPlaced(connection, change.face) ?: return null
    checkPicture(connection, face.asset, change.rendering)
    if (face.before == change.place) return null
    checkFree(connection, face.asset, face.face, change.place)
    val placed = Placed(face.face, face.asset, change.rendering, face.before, change.place, face.drawn)
    val command = insert(connection, Field.FACE_PLACE, value = true, places = listOf(placed.queued()))
    applyToFaces(connection, listOf(face.face))
    return PeopleUndo(PeopleUndo.Means.Commands(listOf(PeopleUndo.Done(command, placed = placed))))
}

private fun dismiss(
    connection: SQLiteConnection,
    change: FaceChange.Dismiss,
): PeopleUndo? {
    val placed = readPlaced(connection, change.face) ?: return null
    val whose = connection.query("SELECT person_id FROM faces WHERE key = ?", change.face) { it.textOrNull(0) }.single()
    val command =
        insert(
            connection,
            Field.FACE,
            value = false,
            faces = listOf(placed.face to null),
            places = listOf(placed.queued()),
        )
    applyToFaces(connection, listOf(placed.face))
    val done = PeopleUndo.Done(command, before = listOf(placed.face to whose), placed = placed)
    return PeopleUndo(PeopleUndo.Means.Commands(listOf(done)))
}

private fun Placed.queued() = QueuedPlace(face, after, rendering)

/** The face with this [key] as one about to go; null when there is none, or it has gone. */
private fun readPlaced(
    connection: SQLiteConnection,
    key: Long,
): Placed? =
    connection
        .query(
            """
            SELECT id, asset_id, e.rendering_id, drawn, "left", top, width, height
            FROM faces LEFT JOIN edits e USING (asset_id) WHERE key = ? AND NOT ${isGone("faces.id")}
            """,
            key,
        ) {
            Placed(
                face = it.getText(0),
                asset = it.getText(1),
                rendering = it.textOrNull(2),
                before = areaOf(it, 4),
                after = null,
                drawn = it.getLong(3) == 1L,
            )
        }.firstOrNull()

private fun put(
    connection: SQLiteConnection,
    face: Placed,
    place: Area,
) = connection.run(
    """
    INSERT OR IGNORE INTO faces (id, asset_id, "left", top, width, height, drawn, generation)
    VALUES (?, ?, ?, ?, ?, ?, ?, $ONLY_HERE)
    """,
    face.face,
    face.asset,
    place.left,
    place.top,
    place.width,
    place.height,
    face.drawn,
)

private fun shows(
    connection: SQLiteConnection,
    asset: String,
    rendering: String?,
): Boolean {
    val shown = connection.query("SELECT rendering_id FROM edits WHERE asset_id = ?", asset) { it.textOrNull(0) }
    return shown.firstOrNull() == rendering
}

private fun checkPicture(
    connection: SQLiteConnection,
    asset: String,
    rendering: String?,
) {
    // What the phone draws itself the server knows no places in.
    if (!shows(connection, asset, rendering) || readRedrawn(connection, asset) != null) {
        throw Impossible("picture_changed")
    }
}

/** As the server will: two frames around one face are one too many. */
private fun checkFree(
    connection: SQLiteConnection,
    asset: String,
    face: String,
    place: Area,
) {
    val sql =
        """
        SELECT "left", top, width, height FROM faces
        WHERE asset_id = ? AND id <> ? AND width > 0 AND NOT ${isGone("faces.id")}
        """
    val others = connection.query(sql, asset, face) { areaOf(it, 0) }
    if (others.any { it.overlap(place) >= SAME_FACE }) throw Impossible("place_taken")
}

/** Has [face] be where it was before a change that is taken back; null when it was changed again since. */
internal fun restored(
    connection: SQLiteConnection,
    face: Placed,
): QueuedPlace? {
    val now =
        connection
            .query(
                """
                SELECT "left", top, width, height, person_id FROM faces WHERE id = ? AND NOT ${isGone("faces.id")}
                """,
                face.face,
            ) { areaOf(it, 0) to it.textOrNull(4) }
            .firstOrNull()
    if (now?.first != face.after) return null
    if (face.before == null) {
        // The server keeps a face it added that has a name by now.
        return if (now?.second == null) QueuedPlace(face.face, area = null, face.rendering) else null
    }
    // One that is gone from the server already needs a place to come back to, which another picture does not have.
    put(connection, face, face.before.takeIf { shows(connection, face.asset, face.rendering) } ?: NOWHERE)
    return QueuedPlace(face.face, face.before, face.rendering)
}

/** The place of a face the picture shows nothing of. */
internal val NOWHERE = Area(0.0, 0.0, 0.0, 0.0)

internal fun areaOf(
    row: SQLiteStatement,
    first: Int,
) = Area(row.getDouble(first), row.getDouble(first + 1), row.getDouble(first + 2), row.getDouble(first + 3))

/** Where the [change] with this id puts a face; null for one that is not about that. */
internal fun placeOf(
    connection: SQLiteConnection,
    change: Long,
): QueuedPlace? =
    connection
        .query(
            """SELECT face_id, rendering_id, "left", top, width, height FROM change_places WHERE change_id = ?""",
            change,
        ) { QueuedPlace(it.getText(0), if (it.isNull(2)) null else areaOf(it, 2), it.textOrNull(1)) }
        .firstOrNull()

/**
 * Lays the queued changes over where faces are, as [CorrectionOverlay] does over when and where assets were taken: the
 * few faces they are about have what the server said put aside in the table `unplaced`.
 */
internal class PlaceOverlay(
    private val connection: SQLiteConnection,
) : AutoCloseable {
    private val isIdle =
        connection
            .query("SELECT EXISTS (SELECT 1 FROM unplaced) OR EXISTS (SELECT 1 FROM change_places)") { it.getLong(0) }
            .single() == 0L
    private val statements = ArrayList<SQLiteStatement>()

    private fun prepared(sql: String) = lazy { connection.prepare(sql).also(statements::add) }

    private val queued by prepared(
        """
        SELECT p."left", p.top, p.width, p.height
        FROM change_places p JOIN faces f ON f.id = p.face_id LEFT JOIN edits e ON e.asset_id = f.asset_id
        WHERE p.face_id = ? AND p."left" IS NOT NULL AND p.rendering_id IS e.rendering_id
        ORDER BY p.change_id DESC LIMIT 1
        """,
    )
    private val putAside by prepared(
        """
        INSERT OR IGNORE INTO unplaced SELECT id, "left", top, width, height FROM faces WHERE id = ?
        """,
    )
    private val show by prepared("""UPDATE faces SET ("left", top, width, height) = (?, ?, ?, ?) WHERE id = ?""")
    private val giveBack by prepared(
        """
        UPDATE faces SET ("left", top, width, height) = (u."left", u.top, u.width, u.height)
        FROM unplaced u WHERE u.face_id = faces.id AND faces.id = ?
        """,
    )
    private val forget by prepared("DELETE FROM unplaced WHERE face_id = ?")
    private val drop by prepared(
        """
        DELETE FROM faces WHERE id = ?1 AND generation = $ONLY_HERE
            AND NOT EXISTS (SELECT 1 FROM change_places WHERE face_id = ?1)
        """,
    )

    /** The server has just said anew where the face is. */
    fun arrived(face: String) {
        if (isIdle) return
        forget.again(face)
        apply(face)
    }

    fun apply(face: String) {
        queued.reset()
        val place = queued.bind(face).rows { areaOf(it, 0) }.firstOrNull()
        if (place == null) {
            giveBack.again(face)
            forget.again(face)
        } else {
            putAside.again(face)
            show.again(place.left, place.top, place.width, place.height, face)
        }
        drop.again(face)
    }

    override fun close() = statements.forEach { it.close() }
}

/** What a queued command about the frame of a face says beside its type. */
internal fun JsonObjectBuilder.putFrame(change: QueuedChange) {
    val place = checkNotNull(change.place)
    put("faceId", place.face)
    if (change.field == Field.FACE && change.value) put("assetId", change.assetIds.single())
    place.area?.let {
        putJsonObject("place") {
            put("left", it.left)
            put("top", it.top)
            put("width", it.width)
            put("height", it.height)
        }
        place.rendering?.let { id -> put("renderingId", id) }
    }
}
