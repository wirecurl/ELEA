package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement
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
    /** Null while nobody knows whose it is. */
    val person: Person?,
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

/** The people as `id`, `library_id`, `name`, `hidden` and `cover_face_id`. */
internal const val PEOPLE = "SELECT id, library_id, name, hidden, cover_face_id FROM people"

/** What [faceOf] reads of a face `f` in an asset `a`. */
private const val FACE_COLUMNS = """f.key, f."left", f.top, f.width, f.height, a.thumbhash"""

/**
 * People as [Person] and [PersonSummary] have them, who are `p`; `?1` is the shared library. The face chosen for a person
 * stands for them as long as it is theirs, else their largest. Beside max(), SQLite takes the other columns from the
 * row that has it.
 */
private const val SUMMARIES =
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
): List<SeenFace> =
    connection.query(
        """
        SELECT $FACE_COLUMNS, p.id, p.name, p.hidden, p.library_id IS ?1
        FROM assets a JOIN faces f ON f.asset_id = a.id
            LEFT JOIN ($PEOPLE) p ON p.id = f.person_id AND p.library_id = a.library_id
        WHERE a.key = ?2 ORDER BY p.name IS NULL, f."left", f.id
        """,
        sharedLibrary(connection),
        key,
    ) { SeenFace(faceOf(it, 0), if (it.isNull(6)) null else personOf(it, 6)) }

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
