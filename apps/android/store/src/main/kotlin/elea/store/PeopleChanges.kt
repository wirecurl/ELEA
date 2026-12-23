package elea.store

import androidx.sqlite.SQLiteConnection
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.putJsonObject

/** Faces of one library, which a user says something about. */
public sealed class Faces {
    /** Those with these [keys]. */
    public class Of(
        public val keys: LongArray,
    ) : Faces()

    /** Those of a [person] in the photos with these [keys] and in the rest of their stacks. */
    public class InPhotos(
        public val person: String,
        public val keys: LongArray,
    ) : Faces()
}

/**
 * What a user does to the [person] with this id. Each can be decided without the server: it is about faces and a
 * person the user sees. Making two people one is not, since nobody here knows what the server made of either meanwhile,
 * see [Library.merge].
 */
public sealed class PersonChange {
    public abstract val person: String

    /** Makes a person of [faces], who has a [name] or none. The id comes from here, so that more can follow at once. */
    public class Create(
        public val faces: Faces,
        public val name: String?,
    ) : PersonChange() {
        override val person: String = newId()
    }

    /** Gives the person a [name] of 1 to 100 characters, or takes it away. */
    public class Rename(
        override val person: String,
        public val name: String?,
    ) : PersonChange()

    /** Leaves the person out where people are listed, or not any more. */
    public class Hide(
        override val person: String,
        public val hidden: Boolean,
    ) : PersonChange()

    /** Has the [face] with this key, which is theirs, stand for the person. */
    public class Cover(
        override val person: String,
        public val face: Long,
    ) : PersonChange()

    /** Says that [faces] are the person's. */
    public class Assign(
        override val person: String,
        public val faces: Faces,
    ) : PersonChange()

    /** Says that [faces] are not the person's. */
    public class Reject(
        override val person: String,
        public val faces: Faces,
    ) : PersonChange()
}

/** What takes a change to people back. */
public class PeopleUndo internal constructor(
    internal val means: Means,
) {
    /** The commands to take back, in the order they were made; none if the opposite does it. */
    internal val commands: List<Done> get() = (means as? Means.Commands)?.done.orEmpty()

    internal sealed class Means {
        /** Another change that says the opposite. */
        class Opposite(
            val change: PersonChange,
        ) : Means()

        /** Having the server undo what these commands did, in the order they were made. */
        class Commands(
            val done: List<Done>,
        ) : Means()
    }

    /** A command that gave faces to [person], or to nobody if that is null. */
    internal class Done(
        val command: String,
        val person: String? = null,
        /** Whether it made the person. */
        val made: Boolean = false,
        /** Whose each of the faces was before. */
        val before: List<Pair<String, String?>> = emptyList(),
        /** The face it added, moved or took away. */
        val placed: Placed? = null,
    )
}

/** The most faces, or photos to take them from, the server takes in one command. */
private const val MAX_COMMAND_FACES = 1000

/** The person whose faces are after a queued change, and else the [server]'s, for the [face] with this id, all in SQL. */
internal fun personOfFace(
    face: String,
    server: String,
): String =
    """
    iif(EXISTS (SELECT 1 FROM change_faces WHERE face_id = $face),
        (SELECT q.person_id FROM change_faces q WHERE q.face_id = $face ORDER BY q.change_id DESC LIMIT 1), $server)
    """

/** Shows whose the faces with these ids are, and where, with the queued changes on top. */
internal fun applyToFaces(
    connection: SQLiteConnection,
    faces: Collection<String>,
) {
    connection
        .prepare("UPDATE faces SET person_id = ${personOfFace("faces.id", "server_person_id")} WHERE id = ?")
        .use { show -> faces.forEach { show.again(it) } }
    PlaceOverlay(connection).use { places -> faces.forEach(places::apply) }
}

/** Shows [change] and queues it for the server; null when it changes nothing, else what takes it back. */
internal fun enqueue(
    connection: SQLiteConnection,
    change: PersonChange,
): PeopleUndo? {
    if (change is PersonChange.Create) return setFaces(connection, change.faces, change.person, change.person, change)
    val (person, _, face) = readPerson(connection, change.person) ?: return null
    return when (change) {
        is PersonChange.Assign -> {
            setFaces(connection, change.faces, person.id, person.id)
        }

        is PersonChange.Reject -> {
            setFaces(connection, change.faces, person.id, to = null)
        }

        is PersonChange.Rename -> {
            if (change.name == person.name) return null
            insert(connection, Field.PERSON_NAME, change.name != null, change.name, person = person.id)
            undoneBy(PersonChange.Rename(person.id, person.name))
        }

        is PersonChange.Hide -> {
            if (change.hidden == person.isHidden) return null
            insert(connection, Field.PERSON_HIDDEN, change.hidden, person = person.id)
            undoneBy(PersonChange.Hide(person.id, person.isHidden))
        }

        is PersonChange.Cover -> {
            if (face == null || change.face == face.key) return null
            val sql = "SELECT id FROM faces WHERE key = ? AND person_id = ?"
            val chosen =
                connection.query(sql, change.face, person.id) { it.getText(0) }.firstOrNull() ?: return null
            insert(connection, Field.PERSON_COVER, true, name = chosen, person = person.id)
            undoneBy(PersonChange.Cover(person.id, face.key))
        }
    }
}

private fun undoneBy(change: PersonChange) = PeopleUndo(PeopleUndo.Means.Opposite(change))

/** Faces a command is about, each with whose it was, and the photos that name them there, if any do. */
private class Batch(
    val faces: List<Pair<String, String?>>,
    val photos: List<String> = emptyList(),
)

/**
 * Has [faces] be [to], who is the [person] or nobody, as far as they are of the person's library, and not that already.
 * The first command makes the person if they are [new].
 */
private fun setFaces(
    connection: SQLiteConnection,
    faces: Faces,
    person: String,
    to: String?,
    new: PersonChange.Create? = null,
): PeopleUndo? {
    val library =
        if (new == null) {
            connection.query("SELECT library_id FROM ($PEOPLE) WHERE id = ?", person) { it.getText(0) }.single()
        } else {
            null
        }
    val changes = { before: String? -> before != to && (to != null || before == person) }
    val batches =
        when (faces) {
            is Faces.Of -> batchesOf(connection, faces, library) { it == null || changes(it) }
            is Faces.InPhotos -> batchesOf(connection, faces, library, changes)
        }
    val done =
        batches.mapIndexed { index, batch ->
            val makes = new != null && index == 0
            val command =
                insert(
                    connection,
                    if (makes) Field.PERSON else Field.PERSON_FACES,
                    value = to != null,
                    name = if (makes) new.name else null,
                    assetIds = batch.photos,
                    person = person,
                    photosOf = (faces as? Faces.InPhotos)?.person,
                    faces = batch.faces.map { (face) -> face to to },
                )
            applyToFaces(connection, batch.faces.map { it.first })
            PeopleUndo.Done(command, to, makes, batch.faces)
        }
    return if (done.isEmpty()) null else PeopleUndo(PeopleUndo.Means.Commands(done))
}

/** Those of [library], or without one of the first one's, whose person [changes]. */
private fun batchesOf(
    connection: SQLiteConnection,
    faces: Faces.Of,
    library: String?,
    changes: (String?) -> Boolean,
): List<Batch> {
    val sql =
        """
        SELECT f.id, f.person_id, a.library_id FROM faces f JOIN assets a ON a.id = f.asset_id
        WHERE f.key IN (SELECT value FROM json_each(?)) ORDER BY f.key
        """
    val found =
        connection.query(sql, jsonOf(faces.keys.asList())) { Triple(it.getText(0), it.textOrNull(1), it.getText(2)) }
    val one = library ?: found.firstOrNull()?.third
    return found
        .filter { (_, before, of) -> of == one && changes(before) }
        .chunked(MAX_COMMAND_FACES) { chunk -> Batch(chunk.map { (face, before) -> face to before }) }
}

/** The photos stand for the faces in the command, so that one gone meanwhile does not hold back the others. */
private fun batchesOf(
    connection: SQLiteConnection,
    faces: Faces.InPhotos,
    library: String?,
    changes: (String?) -> Boolean,
): List<Batch> {
    if (!changes(faces.person)) return emptyList()
    val sql =
        """
        SELECT s.id, f.id FROM assets s JOIN assets a ON a.key = s.key OR a.stack_id = s.stack_id
            JOIN faces f ON f.asset_id = a.id AND f.person_id = ?2
        WHERE s.key = ?1 AND a.library_id = (SELECT library_id FROM ($PEOPLE) WHERE id = ?2)
            AND (?3 IS NULL OR a.library_id = ?3)
        """
    val seen = HashSet<String>()
    return connection
        .prepare(sql)
        .use { inPhoto ->
            faces.keys.distinct().mapNotNull { key ->
                inPhoto.reset()
                val found = inPhoto.bind(key, faces.person, library).rows { it.getText(0) to it.getText(1) }
                // Another photo of the same stack has brought them already.
                val new = found.filter { seen.add(it.second) }
                new.firstOrNull()?.let { (photo) -> photo to new.map { it.second to faces.person } }
            }
        }.chunked(MAX_COMMAND_FACES) { chunk -> Batch(chunk.flatMap { it.second }, chunk.map { it.first }) }
}

/** Takes back what [undo] is for, as far as nobody changed it since; says whether that changes anything. */
internal fun undo(
    connection: SQLiteConnection,
    undo: PeopleUndo,
): Boolean {
    when (val means = undo.means) {
        is PeopleUndo.Means.Opposite -> {
            return enqueue(connection, means.change) != null
        }

        is PeopleUndo.Means.Commands -> {
            means.done.asReversed().forEach { done ->
                val place = done.placed?.let { restored(connection, it) }
                val before =
                    connection.prepare("SELECT 1 FROM faces WHERE id = ? AND person_id IS ?").use { still ->
                        done.before.filter { (face) ->
                            still.reset()
                            still.bind(face, done.person).step()
                        }
                    }
                insert(
                    connection,
                    Field.PEOPLE_UNDO,
                    value = false,
                    name = done.command,
                    person = done.person.takeIf { done.made },
                    faces = before,
                    places = listOfNotNull(place),
                )
                applyToFaces(connection, before.map { it.first } + listOfNotNull(place?.face))
            }
            return true
        }
    }
}

/** The change of people as the command `POST /api/commands` takes. */
internal fun QueuedChange.peopleCommand(): JsonObject =
    buildJsonObject {
        put(
            "type",
            when (field) {
                Field.PERSON -> "createPerson"
                Field.PERSON_NAME -> "renamePerson"
                Field.PERSON_HIDDEN -> "setPersonHidden"
                Field.PERSON_COVER -> "setPersonCover"
                Field.PERSON_FACES -> if (value) "assignFaces" else "rejectFaces"
                Field.PEOPLE_UNDO -> "undoPeopleEdit"
                Field.FACE -> if (value) "addFace" else "dismissFace"
                Field.FACE_PLACE -> "moveFace"
                else -> error("not about people")
            },
        )
        when (field) {
            Field.PEOPLE_UNDO -> put("commandId", name)
            Field.FACE, Field.FACE_PLACE -> putFrame(this@peopleCommand)
            else -> put("personId", person)
        }
        when (field) {
            Field.PERSON, Field.PERSON_NAME -> {
                put("name", name)
            }

            Field.PERSON_HIDDEN -> {
                put("hidden", value)
            }

            Field.PERSON_COVER -> {
                put("faceId", name)
            }

            else -> {}
        }
        if (field == Field.PERSON || field == Field.PERSON_FACES) putFaces(this@peopleCommand)
    }

private fun JsonObjectBuilder.putFaces(change: QueuedChange) {
    putJsonObject("faces") {
        put("by", if (change.photosOf == null) "ids" else "photos")
        change.photosOf?.let { put("personId", it) }
        val (list, ids) = if (change.photosOf == null) "faceIds" to change.faceIds else "assetIds" to change.assetIds
        putJsonArray(list) { ids.forEach { add(it) } }
    }
}

internal fun mergeCommand(
    kept: String,
    others: List<String>,
): JsonObject =
    buildJsonObject {
        put("type", "mergePeople")
        put("personId", kept)
        putJsonArray("otherIds") { others.forEach { add(it) } }
    }

internal fun apartCommand(
    person: String,
    other: String,
): JsonObject =
    buildJsonObject {
        put("type", "keepPeopleApart")
        put("personId", person)
        put("otherId", other)
    }
