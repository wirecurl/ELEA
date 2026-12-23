package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement
import elea.core.Area
import kotlinx.serialization.Serializable
import java.nio.ByteBuffer

/** A person the photos of one library show; the same for all its members. */
public data class Person(
    val id: String,
    /** Null until somebody named them. */
    val name: String?,
    val isHidden: Boolean,
    /** Whether they are of the shared library instead of the personal one, which never have people in common. */
    val isShared: Boolean,
)

/** A person and what the library has of them. */
public data class PersonSummary(
    val person: Person,
    /** How many photos the library shows them in, a stack as one. */
    val count: Int,
    /** Stands for them; null while there is none outside the trash. */
    val face: Face?,
)

/** A face, by the [key] the store has for it. */
public data class Face(
    val key: Long,
    /** Changes whenever the server cuts it out anew. */
    val version: Int,
)

/** A [face] in a photo, and whose it is. */
public data class SeenFace(
    val face: Face,
    /** The id the server has for it. */
    val id: String,
    /** Null while nobody knows whose it is. */
    val person: Person?,
    /** Where it is in the picture shown; null when an edit cut it away. */
    val place: Area? = null,
    /** Whether a user drew it on this phone. Of any other, only the details of the photo tell. */
    val isDrawnHere: Boolean = false,
)

/** The people of a library, and how much the phone can say about them. */
public data class People(
    /** Those with a name first, then those in the most photos. */
    val all: List<PersonSummary>,
    /** Whether everyone the server knows has arrived; until then somebody may be missing. */
    val complete: Boolean,
    /** Whether the server looks for faces; null before it has told. */
    val findsFaces: Boolean?,
)

/** The last queued change of a [field] of the person `p`, as [column] has it; null without one. */
private fun queuedOf(
    field: Field,
    column: String,
) =
    "(SELECT c.$column FROM changes c WHERE c.person_id = p.id AND c.field = '${field.text}' ORDER BY c.id DESC LIMIT 1)"

/**
 * The people as `id`, `library_id`, `name`, `hidden` and `cover_face_id`: those the server has and those queued changes
 * make, who are of the library of their faces, with the queued changes on top and without those who are taken back.
 */
internal val PEOPLE =
    """
    SELECT p.id, p.library_id, iif(n.id IS NULL, p.name, n.name) AS name,
        ifnull(${queuedOf(Field.PERSON_HIDDEN, "value")}, p.hidden) AS hidden,
        ifnull(${queuedOf(Field.PERSON_COVER, "name")}, p.cover_face_id) AS cover_face_id
    FROM (
        SELECT id, library_id, name, hidden, cover_face_id FROM people
        UNION ALL
        SELECT c.person_id, a.library_id, NULL, 0, NULL
        FROM changes c JOIN change_faces i ON i.change_id = c.id JOIN faces f ON f.id = i.face_id
            JOIN assets a ON a.id = f.asset_id
        WHERE c.field = '${Field.PERSON.text}' AND c.person_id NOT IN (SELECT id FROM people) GROUP BY c.person_id
    ) p LEFT JOIN changes n ON n.id = (
        SELECT max(c.id) FROM changes c
        WHERE c.person_id = p.id AND c.field IN ('${Field.PERSON.text}', '${Field.PERSON_NAME.text}'))
    WHERE p.id NOT IN (
        SELECT person_id FROM changes WHERE field = '${Field.PEOPLE_UNDO.text}' AND person_id IS NOT NULL)
    """

/** What [faceOf] reads of a face `f` in an asset `a`: the server cuts its picture out of what it shows itself. */
private const val FACE_COLUMNS =
    """
    f.key, f."left", f.top, f.width, f.height,
        ifnull((SELECT r.thumbhash FROM redrawn r WHERE r.asset_id = a.id), a.thumbhash)
    """

/**
 * People as [Person] and [PersonSummary] have them, who are `p`; `?1` is the shared library. The face chosen for a person
 * stands for them as long as it is theirs, else their largest. Beside max(), SQLite takes the other columns from the
 * row that has it.
 */
private val SUMMARIES =
    """
    SELECT p.id, p.name, p.hidden, p.library_id IS ?1,
        count(DISTINCT iif(a.archived = 0, ifnull(a.stack_id, a.id), NULL)) AS photos,
        $FACE_COLUMNS, max(iif(a.id IS NULL, NULL, iif(f.id IS p.cover_face_id, 2, f.width * f.height))) AS best
    FROM ($PEOPLE) p LEFT JOIN faces f ON f.person_id = p.id
        LEFT JOIN assets a ON a.id = f.asset_id AND a.trashed = 0 AND a.library_id = p.library_id
    """

/**
 * The people of [scope], also the hidden ones. One without a name whom the library shows in no photo is left out, since
 * nothing would tell who that is.
 */
internal fun readPeople(
    connection: SQLiteConnection,
    scope: Scope,
): People {
    val of =
        when (scope) {
            Scope.ALL -> ""
            Scope.PERSONAL -> "WHERE p.library_id IS NOT ?1"
            Scope.SHARED -> "WHERE p.library_id = ?1"
        }
    val all =
        connection.query(
            """
            $SUMMARIES $of GROUP BY p.id HAVING p.name IS NOT NULL OR photos > 0
            ORDER BY p.name IS NULL, photos DESC, p.id
            """,
            sharedLibrary(connection),
            row = ::summaryOf,
        )
    return connection
        .query("SELECT complete AND NOT resyncing, finds_faces FROM sync_state") {
            People(all, complete = it.getLong(0) == 1L, findsFaces = it.longOrNull(1)?.let { finds -> finds == 1L })
        }.single()
}

/** The person with this [id]; null when there is none. */
internal fun readPerson(
    connection: SQLiteConnection,
    id: String,
): PersonSummary? =
    connection
        .query("$SUMMARIES WHERE p.id = ?2 GROUP BY p.id", sharedLibrary(connection), id, row = ::summaryOf)
        .firstOrNull()

private fun summaryOf(row: SQLiteStatement) =
    PersonSummary(personOf(row, 0), count = row.getLong(4).toInt(), face = if (row.isNull(11)) null else faceOf(row, 5))

private fun faceOf(
    row: SQLiteStatement,
    first: Int,
): Face {
    val box = ByteBuffer.allocate(4 * Double.SIZE_BYTES)
    for (column in 1..4) box.putDouble(row.getDouble(first + column))
    val thumbhash = if (row.isNull(first + 5)) ByteArray(0) else row.getBlob(first + 5)
    return Face(row.getLong(first), versionOf(box.array() + thumbhash))
}

private fun personOf(
    row: SQLiteStatement,
    first: Int,
) = Person(
    id = row.getText(first),
    name = row.textOrNull(first + 1),
    isHidden = row.getLong(first + 2) == 1L,
    isShared = row.getLong(first + 3) == 1L,
)

/** The faces in the asset with this [key], those of people with a name first, else from left to right. */
internal fun readFaces(
    connection: SQLiteConnection,
    key: Long,
): List<SeenFace> {
    val placing = placingOf(connection, key)
    return connection.query(
        """
        SELECT $FACE_COLUMNS, f.id, p.id, p.name, p.hidden, p.library_id IS ?1, f.drawn
        FROM assets a JOIN faces f ON f.asset_id = a.id
            LEFT JOIN ($PEOPLE) p ON p.id = f.person_id AND p.library_id = a.library_id
        WHERE a.key = ?2 AND NOT ${isGone("f.id")} ORDER BY p.name IS NULL, f."left", f.id
        """,
        sharedLibrary(connection),
        key,
    ) {
        SeenFace(
            faceOf(it, 0),
            id = it.getText(6),
            person = if (it.isNull(7)) null else personOf(it, 7),
            place = areaOf(it, 1).seen(placing),
            isDrawnHere = it.getLong(11) == 1L,
        )
    }
}

private fun placingOf(
    connection: SQLiteConnection,
    key: Long,
): ((Area) -> Area)? =
    connection
        .query("SELECT id FROM assets WHERE key = ?", key) { it.getText(0) }
        .firstOrNull()
        ?.let { readPlacing(connection, it) }

/** Where the photo shows a face at this place, after [placing] it; null when an edit cut it away. */
private fun Area.seen(placing: ((Area) -> Area)?): Area? =
    takeIf { it.isSome }?.let { placing?.invoke(it) ?: it }?.takeIf { it.isSome }

private val Area.isSome get() = width > 0 && height > 0

/** The faces of the person with this [id] that may stand for them, the largest first. */
internal fun readFacesOf(
    connection: SQLiteConnection,
    id: String,
): List<Face> =
    connection.query(
        """
        SELECT $FACE_COLUMNS FROM ($PEOPLE) p JOIN faces f ON f.person_id = p.id
            JOIN assets a ON a.id = f.asset_id AND a.trashed = 0 AND a.library_id = p.library_id
        WHERE p.id = ? ORDER BY f.width * f.height DESC, f.id
        """,
        id,
    ) { faceOf(it, 0) }

/** The id the server has for the face with this [key], and its version now; null when the store has no such face. */
internal fun readFace(
    connection: SQLiteConnection,
    key: Long,
): Pair<String, Int>? =
    connection
        .query(
            "SELECT $FACE_COLUMNS, f.id FROM faces f JOIN assets a ON a.id = f.asset_id WHERE f.key = ?",
            key,
        ) { it.getText(6) to faceOf(it, 0).version }
        .firstOrNull()

/**
 * Where the face with this [key] has to be cut out of its photo here, as long as the server has not heard of its place;
 * null when the server can be asked for its picture.
 */
internal fun readCutOut(
    connection: SQLiteConnection,
    key: Long,
): CutOut? =
    connection
        .query(
            """
            SELECT a.key, f."left", f.top, f.width, f.height FROM faces f JOIN assets a ON a.id = f.asset_id
            WHERE f.key = ? AND f.width > 0 AND EXISTS (
                SELECT 1 FROM change_places p JOIN changes c ON c.id = p.change_id
                WHERE p.face_id = f.id AND p."left" IS NOT NULL AND c.sent_before_sync IS NULL)
            """,
            key,
        ) { it.getLong(0) to areaOf(it, 1) }
        .firstOrNull()
        ?.let { (photo, place) -> place.seen(placingOf(connection, photo))?.let { CutOut(photo, it) } }

/** What `GET /api/people` says beside the people, whom the sync brings. */
@Serializable
internal class PeopleAnswer(
    val enabled: Boolean,
    val suggestionCount: Int,
)

/** Remembers whether the server [finds] faces; says whether that is news. */
internal fun keepFindsFaces(
    connection: SQLiteConnection,
    finds: Boolean,
): Boolean =
    connection
        .query("UPDATE sync_state SET finds_faces = ? WHERE finds_faces IS NOT ?1 RETURNING 1", finds) {}
        .isNotEmpty()

/** What the server is not sure about, for the user to answer. */
public class Suggestions(
    /** Pairs who may be one person, the most likely first. */
    public val alike: List<Pair<PersonSummary, PersonSummary>>,
    public val faces: List<SuggestedFaces>,
)

/** Some of the [faces] that may be the [person], the best looking first, of [count] in all. */
public class SuggestedFaces(
    public val person: PersonSummary,
    public val faces: List<Face>,
    public val count: Int,
)

/** What `GET /api/people/suggestions` says. The people in it are as the store has them. */
@Serializable
internal class SuggestionsAnswer(
    val faces: List<OfPerson>,
    val alike: List<Pair>,
) {
    @Serializable
    class OfPerson(
        val personId: String,
        val faces: List<FaceRef>,
        val count: Int,
    )

    @Serializable
    class FaceRef(
        val id: String,
    )

    @Serializable
    class Pair(
        val personId: String,
        val otherId: String,
    )
}

internal fun readSuggestions(
    connection: SQLiteConnection,
    answer: SuggestionsAnswer,
): Suggestions {
    val people = HashMap<String, PersonSummary?>()

    fun person(id: String) = people.getOrPut(id) { readPerson(connection, id)?.takeIf { !it.person.isHidden } }
    val open =
        """
        SELECT $FACE_COLUMNS FROM faces f JOIN assets a ON a.id = f.asset_id
        WHERE f.id = ? AND f.person_id IS NULL AND a.trashed = 0
            AND NOT EXISTS (SELECT 1 FROM change_faces WHERE face_id = f.id)
        """
    return Suggestions(
        alike =
            answer.alike.mapNotNull { pair ->
                person(pair.personId)?.let { one -> person(pair.otherId)?.let { other -> one to other } }
            },
        faces =
            answer.faces.mapNotNull { suggested ->
                val faces = suggested.faces.flatMap { face -> connection.query(open, face.id) { faceOf(it, 0) } }
                val count = suggested.count - (suggested.faces.size - faces.size)
                person(suggested.personId)?.takeIf { faces.isNotEmpty() }?.let { SuggestedFaces(it, faces, count) }
            },
    )
}
