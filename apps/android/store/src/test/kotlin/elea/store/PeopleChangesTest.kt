package elea.store

import kotlinx.serialization.json.jsonPrimitive
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.util.UUID

/** What a user says about people, as the queue shows it and against what the server says meanwhile. */
class PeopleChangesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var mirror: Mirror
    private lateinit var changes: Changes

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        mirror = Mirror(database)
        changes = Changes(database)
        sync(
            page(
                libraries = listOf(library(), library(SHARED, "shared")),
                assets =
                    listOf(
                        asset(1),
                        asset(2, stack = 9),
                        asset(3, stack = 9),
                        asset(4),
                        asset(5, library = SHARED),
                    ),
                stacks = listOf(stack(9, keyAsset = 2)),
                people = listOf(ada, person(21), person(22, name = "Cy", library = SHARED)),
                faces = faces,
            ),
        )
    }

    private val ada = person(20, name = "Ada", cover = 30)
    private val faces =
        listOf(
            face(30, asset = 1, person = 20),
            face(31, asset = 2, person = 20),
            face(32, asset = 3, person = 20),
            face(33, asset = 4, person = 21),
            face(34, asset = 4),
            face(35, asset = 5, person = 22),
        )

    @After
    fun close() = database.close()

    private fun sync(
        page: String,
        number: Long = changes.beginSync(),
    ) = mirror.apply(parsed(page), number)

    private fun keyOf(
        table: String,
        number: Int,
    ) = database.look { it.query("SELECT key FROM $table WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun faces(vararg numbers: Int) = Faces.Of(LongArray(numbers.size) { keyOf("faces", numbers[it]) })

    private fun photos(
        person: Int,
        vararg assets: Int,
    ) = Faces.InPhotos(id(person), LongArray(assets.size) { keyOf("assets", assets[it]) })

    /** The faces of a person, by number; those of nobody without one. */
    private fun of(person: String?) =
        database.look {
            it.query("SELECT id FROM faces WHERE person_id IS ? ORDER BY id", person) { row ->
                row.getText(0).takeLast(4).toInt(16)
            }
        }

    private fun of(person: Int) = of(id(person))

    private fun person(id: String) = database.look { readPerson(it, id) }

    private fun next() = checkNotNull(changes.next())

    private fun command() = next().command().toString()

    private fun sent() = next().also { changes.sent(it.id) }

    private fun refuse(code: String) = changes.refused(next(), code)

    private fun nothing(change: PersonChange) {
        assertNull(changes.enqueue(change))
        assertNull(changes.next())
    }

    @Test
    fun `a name shows at once and goes back to the server's when refused`() {
        val undo = checkNotNull(changes.enqueue(PersonChange.Rename(id(20), "Ida")))
        assertEquals("Ida", person(id(20))?.person?.name)
        assertEquals("""{"type":"renamePerson","personId":"${id(20)}","name":"Ida"}""", command())
        assertNotNull(changes.enqueue(PersonChange.Rename(id(20), null)))
        assertNull(person(id(20))?.person?.name)

        sync(page(people = listOf(person(20, name = "Somebody else's"))))
        assertNull("what waits stays on top", person(id(20))?.person?.name)
        sent()
        assertEquals("""{"type":"renamePerson","personId":"${id(20)}","name":null}""", command())
        assertEquals("invalid_person_name", refuse("invalid_person_name")?.code)
        assertEquals("the one before it was taken", "Ida", person(id(20))?.person?.name)

        assertTrue(changes.enqueue(undo))
        assertEquals("Ada", person(id(20))?.person?.name)
        assertEquals("""{"type":"renamePerson","personId":"${id(20)}","name":"Ada"}""", command())
    }

    @Test
    fun `what is so already is no change`() {
        nothing(PersonChange.Rename(id(20), "Ada"))
        nothing(PersonChange.Rename(id(21), null))
        nothing(PersonChange.Rename(id(29), "Nobody"))
        nothing(PersonChange.Hide(id(20), hidden = false))
        nothing(PersonChange.Cover(id(20), keyOf("faces", 30)))
        nothing(PersonChange.Cover(id(20), keyOf("faces", 33)))
        nothing(PersonChange.Assign(id(20), faces(30)))
        nothing(PersonChange.Assign(id(20), photos(20, 1)))
        nothing(PersonChange.Assign(id(20), Faces.Of(longArrayOf())))
        nothing(PersonChange.Assign(id(20), photos(21, 1)))
        nothing(PersonChange.Reject(id(20), faces(33)))
        nothing(PersonChange.Reject(id(20), photos(20, 4)))
        nothing(PersonChange.Create(Faces.Of(longArrayOf(4711)), "Eve"))
    }

    @Test
    fun `hiding and the face that stands for somebody can be taken back`() {
        val shown = checkNotNull(changes.enqueue(PersonChange.Hide(id(20), hidden = true)))
        assertEquals(true, person(id(20))?.person?.isHidden)
        assertEquals("""{"type":"setPersonHidden","personId":"${id(20)}","hidden":true}""", command())
        changes.enqueue(shown)
        assertEquals(false, person(id(20))?.person?.isHidden)
        repeat(2) { sent() }

        val before = checkNotNull(changes.enqueue(PersonChange.Cover(id(20), keyOf("faces", 31))))
        assertEquals(keyOf("faces", 31), person(id(20))?.face?.key)
        assertEquals("""{"type":"setPersonCover","personId":"${id(20)}","faceId":"${id(31)}"}""", command())
        changes.enqueue(before)
        assertEquals(keyOf("faces", 30), person(id(20))?.face?.key)
    }

    @Test
    fun `faces go to a person of their library and to nobody else`() {
        assertNotNull(changes.enqueue(PersonChange.Assign(id(20), faces(33, 34, 35))))
        assertEquals(listOf(30, 31, 32, 33, 34), of(20))
        assertEquals("not across libraries", listOf(35), of(22))
        assertEquals(
            """{"type":"assignFaces","personId":"${id(20)}","faces":{"by":"ids","faceIds":["${id(33)}","${id(34)}"]}}""",
            command(),
        )
        assertEquals(
            "the unnamed one without faces is no longer listed",
            2,
            database.look { readPeople(it, Scope.ALL) }.all.size,
        )
    }

    @Test
    fun `not this person takes the photos with the rest of their stacks, each stack once`() {
        val undo = checkNotNull(changes.enqueue(PersonChange.Reject(id(20), photos(20, 2, 3, 1, 4))))
        assertEquals(emptyList<Int>(), of(20))
        assertEquals(listOf(30, 31, 32, 34), of(null))
        val change = next()
        assertEquals(
            "rejectFaces",
            change
                .command()
                .getValue("type")
                .jsonPrimitive.content,
        )
        assertEquals(
            """{"by":"photos","personId":"${id(20)}","assetIds":["${id(1)}","${id(2)}"]}""",
            change.command().getValue("faces").toString(),
        )
        assertEquals("the name stays", 0, person(id(20))?.count)

        val rejected = next().commandId
        assertTrue(changes.enqueue(undo))
        assertEquals(listOf(30, 31, 32), of(20))
        sent()
        assertEquals("""{"type":"undoPeopleEdit","commandId":"$rejected"}""", command())
    }

    @Test
    fun `a suggestion can be declined, which shows nothing`() {
        val undo = checkNotNull(changes.enqueue(PersonChange.Reject(id(20), faces(34))))
        assertEquals(listOf(34), of(null))
        assertEquals(listOf(id(34)), next().faceIds)
        assertTrue(changes.enqueue(undo))
        assertEquals(listOf(34), of(null))
    }

    @Test
    fun `somebody new is there at once, and what follows goes to them`() {
        val eve = PersonChange.Create(photos(20, 1), "Eve")
        assertEquals(7, UUID.fromString(eve.person).version())
        checkNotNull(changes.enqueue(eve))
        assertEquals(
            """{"type":"createPerson","personId":"${eve.person}","name":"Eve",""" +
                """"faces":{"by":"photos","personId":"${id(20)}","assetIds":["${id(1)}"]}}""",
            command(),
        )
        assertEquals(Person(eve.person, "Eve", isHidden = false, isShared = false), person(eve.person)?.person)
        assertEquals(1, person(eve.person)?.count)

        changes.enqueue(PersonChange.Rename(eve.person, "Eva"))
        changes.enqueue(PersonChange.Hide(eve.person, hidden = true))
        changes.enqueue(PersonChange.Assign(eve.person, faces(34)))
        assertEquals("Eva" to true, person(eve.person)?.person?.let { it.name to it.isHidden })
        assertEquals(listOf(30, 34), of(eve.person))
        assertEquals(1, database.look { readPeople(it, Scope.SHARED) }.all.size)

        // The server takes them one by one, and a sync brings them all.
        val number = List(4) { sent() }.let { changes.beginSync() }
        val made = page(people = listOf(person(20, name = "Ada", cover = 31)))
        val person = """{"id":"${eve.person}","libraryId":"$PERSONAL","name":"Eva","hidden":true,"coverFaceId":null}"""
        sync(made.replace(""""people":[""", """"people":[$person,"""), number)
        assertEquals("Eva" to true, person(eve.person)?.person?.let { it.name to it.isHidden })
        assertNull(changes.next())
    }

    @Test
    fun `somebody new is of the library of their faces, which are of one`() {
        val eve = PersonChange.Create(faces(35), name = null)
        changes.enqueue(eve)
        assertEquals(true, person(eve.person)?.person?.isShared)
        assertTrue(command().contains(""""name":null"""))

        val bo = PersonChange.Create(faces(34, 35), "Bo")
        changes.enqueue(bo)
        assertEquals(false, person(bo.person)?.person?.isShared)
        assertEquals(listOf(34) to listOf(35), of(bo.person) to of(eve.person))
    }

    @Test
    fun `taking somebody new back leaves nobody`() {
        val eve = PersonChange.Create(faces(30, 34), "Eve")
        val undo = checkNotNull(changes.enqueue(eve))
        changes.enqueue(undo)
        assertNull(person(eve.person))
        assertEquals(listOf(30, 31, 32), of(20))
        assertEquals(listOf(34), of(null))

        sent()
        assertEquals("edit_not_found", refuse("edit_not_found")?.code)
        assertEquals("what the server has shows again", listOf(30, 34), of(eve.person))
    }

    @Test
    fun `an undo leaves alone what changed since`() {
        val undo = checkNotNull(changes.enqueue(PersonChange.Reject(id(20), faces(30, 31))))
        changes.enqueue(PersonChange.Assign(id(21), faces(30)))
        changes.enqueue(undo)
        assertEquals(listOf(31, 32), of(20))
        assertEquals(listOf(30, 33), of(21))
    }

    @Test
    fun `a refusal undoes the change and what would take it back, and is told once`() {
        val undo = checkNotNull(changes.enqueue(PersonChange.Assign(id(21), photos(20, 1))))
        changes.enqueue(undo)
        assertNull("the user took it back themselves", refuse("faces_not_found"))
        assertNull(changes.next())
        assertEquals(listOf(30, 31, 32), of(20))

        changes.enqueue(PersonChange.Assign(id(21), photos(20, 1)))
        changes.enqueue(PersonChange.Hide(id(21), hidden = true))
        assertEquals("person_not_found", refuse("person_not_found")?.code)
        assertEquals("either of them may be gone", Field.PERSON_HIDDEN, next().field)
        assertEquals(listOf(30, 31, 32), of(20))
    }

    @Test
    fun `what waits for somebody who is gone goes with them`() {
        changes.enqueue(PersonChange.Rename(id(20), "Ida"))
        changes.enqueue(PersonChange.Assign(id(21), photos(20, 1)))
        changes.enqueue(PersonChange.Assign(id(20), faces(34)))
        changes.enqueue(PersonChange.Hide(id(21), hidden = true))
        assertEquals("person_not_found", refuse("person_not_found")?.code)
        assertEquals(Field.PERSON_HIDDEN, next().field)
        assertEquals(1, changes.waiting())
        assertEquals("Ada", person(id(20))?.person?.name)
        assertEquals(listOf(30, 31, 32) to listOf(34), of(20) to of(null))
    }

    @Test
    fun `somebody the server does not make is gone with all that followed`() {
        val eve = PersonChange.Create(faces(34), "Eve")
        changes.enqueue(eve)
        changes.enqueue(PersonChange.Rename(eve.person, "Eva"))
        changes.enqueue(checkNotNull(changes.enqueue(PersonChange.Assign(eve.person, faces(33)))))
        assertEquals("faces_not_found", refuse("faces_not_found")?.code)
        assertNull(changes.next())
        assertNull(person(eve.person))
        assertEquals(listOf(33), of(21))
    }

    @Test
    fun `what the server refuses because it is so already is done`() {
        val eve = PersonChange.Create(faces(34), "Eve")
        changes.enqueue(eve)
        assertNull("made when the command first arrived", refuse("person_exists"))
        assertEquals("until a sync says otherwise", "Eve", person(eve.person)?.person?.name)

        changes.enqueue(PersonChange.Reject(id(20), photos(20, 1)))
        assertNull("nobody there any more", refuse("faces_not_found"))
        assertNull(changes.next())
        changes.enqueue(PersonChange.Reject(id(20), faces(31)))
        assertEquals("a face that is gone", "faces_not_found", refuse("faces_not_found")?.code)
        assertEquals(listOf(31, 32), of(20))
    }

    @Test
    fun `a page from before the change does not take it back`() {
        changes.enqueue(PersonChange.Assign(id(21), faces(34)))
        val under = changes.beginSync()
        sent()
        sync(page(faces = listOf(face(34, asset = 4))), under)
        assertEquals("the sync under way may have missed it", listOf(33, 34), of(21))

        val changed = sync(page(faces = listOf(face(34, asset = 4, person = 21))))
        assertEquals(Changed(library = false, people = true, removedFaces = false, removedAssets = false), changed)
        sync(page(faces = listOf(face(34, asset = 4))))
        assertEquals("somebody else took it back", listOf(33), of(21))
    }

    @Test
    fun `a sync that only settles a change of people says so`() {
        changes.enqueue(PersonChange.Hide(id(20), hidden = true))
        sent()
        assertEquals(Changed(library = false, people = true, removedFaces = false, removedAssets = false), sync(page()))
        assertEquals(false, person(id(20))?.person?.isHidden)
    }

    @Test
    fun `changes wait through a resync`() {
        val eve = PersonChange.Create(faces(34), "Eve")
        changes.enqueue(eve)
        changes.enqueue(PersonChange.Reject(id(20), photos(20, 1)))
        mirror.beginResync()
        sync(page(assets = listOf(asset(1), asset(4)), people = listOf(ada), faces = listOf(faces[0], faces[4])))
        assertEquals(emptyList<Int>(), of(20))
        assertEquals(listOf(34), of(eve.person))
        assertEquals("Eve", person(eve.person)?.person?.name)
    }

    @Test
    fun `many faces go out in commands the server takes, and come back together`() {
        val many = 1001..3500
        sync(page(assets = many.map { asset(it) }, faces = many.map { face(10_000 + it, asset = it, person = 21) }))
        val keys = database.look { it.query("SELECT key FROM assets WHERE id > ?", id(1000)) { row -> row.getLong(0) } }
        val eve = PersonChange.Create(Faces.InPhotos(id(21), keys.toLongArray()), "Eve")
        val undo = checkNotNull(changes.enqueue(eve))
        assertEquals(2500, of(eve.person).size)

        val commands = List(3) { sent() }
        assertEquals(listOf(Field.PERSON, Field.PERSON_FACES, Field.PERSON_FACES), commands.map { it.field })
        assertEquals(listOf(1000, 1000, 500), commands.map { it.assetIds.size })
        changes.enqueue(undo)
        assertEquals(emptyList<Int>(), of(eve.person))
        assertNull(person(eve.person))
        assertEquals("the last one first", commands.reversed().map { it.commandId }, List(3) { sent().name })
    }
}
