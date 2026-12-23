package elea.store

import elea.core.Area
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The frames of faces, as the queue shows them and against what the server says meanwhile. */
class FaceChangesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var mirror: Mirror
    private lateinit var changes: Changes

    private val drawn = id(0x900)
    private val place = Area(0.6, 0.6, 0.1, 0.2)
    private val elsewhere = Area(0.1, 0.7, 0.1, 0.1)

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        mirror = Mirror(database)
        changes = Changes(database)
        sync(
            page(
                libraries = listOf(library()),
                assets = listOf(asset(1), asset(2, edit = edit(rendering = 0x900))),
                people = listOf(person(20, name = "Ada")),
                faces = listOf(face(30, asset = 1, person = 20), face(31, asset = 2), face(32, asset = 2, size = 0.0)),
            ),
        )
    }

    @After
    fun close() = database.close()

    private fun sync(
        page: String,
        number: Long = changes.beginSync(),
    ) = mirror.apply(parsed(page), number)

    private fun photo(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun faces(photo: Int = 1) = database.look { readFaces(it, photo(photo)) }

    private fun faceOf(id: String) = faces().single { it.id == id }

    private fun faceOf(number: Int) = faceOf(id(number))

    private fun add(
        whose: Whose? = null,
        at: Area = place,
    ) = checkNotNull(changes.enqueue(FaceChange.Add(photo(1), at, geometry = null, whose)))

    private fun added() = faces().single { it.isDrawnHere }

    private fun next() = checkNotNull(changes.next())

    private fun command() = next().command().toString()

    private fun sent() = next().also { changes.sent(it.id) }

    private fun refuse(code: String) = changes.refused(next(), code)

    private fun json(area: Area) =
        """{"left":${area.left},"top":${area.top},"width":${area.width},"height":${area.height}}"""

    private fun leftovers() =
        database.look { store ->
            listOf("unplaced", "change_places", "change_faces", "changes").sumOf {
                store.query("SELECT count(*) FROM $it") { row -> row.getLong(0) }.single()
            } + store.query("SELECT count(*) FROM faces WHERE generation < 0") { it.getLong(0) }.single()
        }

    @Test
    fun `a marked face is there at once with its name, and the server hears of both`() {
        add(Whose.Of(id(20)))
        val face = added()
        assertEquals(place to "Ada", face.place to face.person?.name)
        assertEquals("a photo with two of them is one", 1, database.look { readPerson(it, id(20)) }?.count)
        assertEquals(
            """{"type":"addFace","faceId":"${face.id}","assetId":"${id(1)}","place":${json(place)}}""",
            command(),
        )
        assertEquals(CutOut(photo(1), place), database.look { readCutOut(it, face.face.key) })
        sent()
        assertNull("the server can be asked", database.look { readCutOut(it, face.face.key) })
        assertEquals(
            """{"type":"assignFaces","personId":"${id(20)}","faces":{"by":"ids","faceIds":["${face.id}"]}}""",
            command(),
        )
        sent()

        val brought =
            """
            {"id":"${face.id}","assetId":"${id(1)}","personId":"${id(20)}",
             "left":0.6,"top":0.6,"width":0.1,"height":0.2}
            """
        sync(page(faces = listOf(brought)))
        assertEquals("nothing about it changed", face, added())
        assertEquals(0L, leftovers())
    }

    @Test
    fun `somebody new is made of a marked face`() {
        val undo = add(Whose.New("Eve"))
        assertEquals("Eve", added().person?.name)
        assertEquals(2, database.look { readPeople(it, Scope.ALL) }.all.size)

        assertTrue(changes.enqueue(undo))
        assertEquals(listOf(id(30)), faces().map { it.id })
        assertEquals(1, database.look { readPeople(it, Scope.ALL) }.all.size)
        val commands = List(4) { sent() }
        assertEquals(listOf(commands[1].commandId, commands[0].commandId), commands.drop(2).map { it.name })
        assertEquals(listOf(Field.FACE, Field.PERSON), commands.take(2).map { it.field })
        sync(page())
        assertEquals(0L, leftovers())
    }

    @Test
    fun `a face the server does not take goes with all that was said about it, and is told once`() {
        val undo = add(Whose.New("Eve"))
        val face = added()
        changes.enqueue(FaceChange.Move(face.face.key, elsewhere, geometry = null))
        changes.enqueue(PersonChange.Hide(checkNotNull(added().person).id, hidden = true))
        changes.enqueue(PersonChange.Assign(id(20), Faces.Of(longArrayOf(face.face.key))))
        assertEquals("place_taken", refuse("place_taken")?.code)
        assertNull(changes.next())
        assertEquals(listOf(id(30)), faces().map { it.id })
        assertEquals(1, database.look { readPeople(it, Scope.ALL) }.all.size)
        assertEquals(0L, leftovers())

        changes.enqueue(undo)
        assertEquals("the page may still offer it", "edit_not_found", refuse("edit_not_found")?.code)
        assertEquals(listOf(id(30)), faces().map { it.id })
    }

    @Test
    fun `a face among others leaves what is said about those when it is refused`() {
        add()
        val face = added()
        changes.enqueue(PersonChange.Reject(id(20), Faces.Of(longArrayOf(faceOf(30).face.key))))
        changes.enqueue(PersonChange.Assign(id(20), Faces.Of(longArrayOf(face.face.key, faceOf(30).face.key))))
        refuse("too_many_faces")
        sent()
        assertEquals(listOf(id(30)), next().faceIds)
        assertEquals("Ada", faceOf(30).person?.name)
    }

    @Test
    fun `a face is refused at once where there is one, or in another picture`() {
        fun refusal(change: FaceChange) = assertThrows(Impossible::class.java) { changes.enqueue(change) }.code
        val taken = Area(0.26, 0.13, 0.2, 0.2)
        assertEquals("place_taken", refusal(FaceChange.Add(photo(1), taken, geometry = null, whose = null)))
        assertEquals("picture_changed", refusal(FaceChange.Add(photo(1), place, drawn, whose = null)))
        assertEquals("picture_changed", refusal(FaceChange.Add(photo(2), place, geometry = null, whose = null)))
        assertEquals(
            "picture_changed",
            refusal(FaceChange.Move(faces(2).first().face.key, place, geometry = null)),
        )
        assertNull("nothing is left of them", changes.next())
        assertEquals(1, faces().size)

        changes.enqueue(FaceChange.Dismiss(faceOf(30).face.key))
        assertNotNull("one that is none takes no place", changes.enqueue(FaceChange.Add(photo(1), taken, null, null)))
    }

    @Test
    fun `a face in an edited photo names the picture its place is in`() {
        changes.enqueue(FaceChange.Add(photo(2), place, drawn, whose = null))
        val face = faces(2).single { it.isDrawnHere }
        assertEquals(
            """{"type":"addFace","faceId":"${face.id}","assetId":"${id(2)}","place":${json(place)},"geometryId":"$drawn"}""",
            command(),
        )
        assertNull("cut away", faces(2).single { it.id == id(32) }.place)

        // Somebody edits the photo before the server hears of it.
        sync(page(assets = listOf(asset(2, edit = edit(rendering = 0x901)))))
        assertEquals("picture_changed", refuse("picture_changed")?.code)
        assertEquals(listOf(id(31), id(32)), faces(2).map { it.id })
    }

    @Test
    fun `a place stays right while only light and colour change`() {
        val face = faces(2).single { it.id == id(31) }
        changes.enqueue(FaceChange.Move(face.face.key, elsewhere, drawn))
        sync(page(assets = listOf(asset(2, edit = edit(rendering = 0x901, geometry = 0x900)))))
        assertEquals(elsewhere, faces(2).single { it.id == id(31) }.place)
        assertNotNull(changes.enqueue(FaceChange.Move(face.face.key, place, drawn)))
    }

    @Test
    fun `a photo with other light alone has the places of its file`() {
        val lit = settings(more = ""","adjustments":{"exposure":1.0}""")
        sync(page(assets = listOf(asset(1, edit = edit(rendering = 0x902, geometry = null, settings = lit)))))
        changes.enqueue(FaceChange.Move(faceOf(30).face.key, elsewhere, geometry = null))
        assertEquals(
            """{"type":"moveFace","faceId":"${id(30)}","place":${json(elsewhere)}}""",
            command(),
        )
    }

    @Test
    fun `a moved frame is where it was put, whatever a page on its way says`() {
        val before = faceOf(30)
        val undo = checkNotNull(changes.enqueue(FaceChange.Move(before.face.key, elsewhere, geometry = null)))
        assertEquals(elsewhere, faceOf(30).place)
        assertNotEquals("another place is another picture", before.face.version, faceOf(30).face.version)
        assertEquals("""{"type":"moveFace","faceId":"${id(30)}","place":${json(elsewhere)}}""", command())
        val under = changes.beginSync()
        sent()
        sync(page(faces = listOf(face(30, asset = 1, person = 20))), under)
        assertEquals(elsewhere, faceOf(30).place)

        assertTrue(changes.enqueue(undo))
        assertEquals(before, faceOf(30))
        assertEquals("undoPeopleEdit", next().command()["type"].toString().trim('"'))
        assertNull(changes.enqueue(FaceChange.Move(before.face.key, checkNotNull(before.place), geometry = null)))
        sent()
        sync(page(faces = listOf(face(30, asset = 1, person = 20))))
        assertEquals(before, faceOf(30))
        assertEquals(0L, leftovers())
    }

    @Test
    fun `a move that is refused puts the frame back where the server has it`() {
        changes.enqueue(FaceChange.Move(faceOf(30).face.key, elsewhere, geometry = null))
        sync(page(faces = listOf(face(30, asset = 1, person = 20, left = 0.3))))
        assertEquals(elsewhere, faceOf(30).place)
        assertEquals("face_not_drawn", refuse("face_not_drawn")?.code)
        assertEquals(Area(0.3, 0.125, 0.2, 0.2), faceOf(30).place)
        assertEquals(0L, leftovers())
    }

    @Test
    fun `a move of a face in a picture that is gone leaves it where the server says`() {
        val face = faces(2).single { it.id == id(31) }
        changes.enqueue(FaceChange.Move(face.face.key, elsewhere, drawn))
        sync(
            page(
                assets = listOf(asset(2, edit = edit(rendering = 0x901))),
                faces = listOf(face(31, asset = 2, left = 0.5)),
            ),
        )
        assertEquals(Area(0.5, 0.125, 0.2, 0.2), faces(2).single { it.id == id(31) }.place)
    }

    @Test
    fun `an undo leaves a frame alone that was moved since`() {
        val key = faceOf(30).face.key
        val undo = checkNotNull(changes.enqueue(FaceChange.Move(key, elsewhere, geometry = null)))
        changes.enqueue(FaceChange.Move(key, place, geometry = null))
        changes.enqueue(undo)
        assertEquals(place, faceOf(30).place)
    }

    @Test
    fun `what is no face is gone from the photo and from its person, until that is taken back`() {
        val before = faceOf(30)
        val undo = checkNotNull(changes.enqueue(FaceChange.Dismiss(before.face.key)))
        assertEquals(emptyList<SeenFace>(), faces())
        assertEquals(0, database.look { readPerson(it, id(20)) }?.count)
        assertNull("only once", changes.enqueue(FaceChange.Dismiss(before.face.key)))
        assertEquals("""{"type":"dismissFace","faceId":"${id(30)}"}""", command())

        assertTrue(changes.enqueue(undo))
        assertEquals(before, faceOf(30))
        sent()
        // The page that says it is gone is of before the undo.
        sync(page(tombstones = listOf(gone("face", id(30)))))
        assertEquals(before, faceOf(30))
        sent()
        sync(page(faces = listOf(face(30, asset = 1, person = 20))))
        assertEquals(before, faceOf(30))
        assertEquals(0L, leftovers())
    }

    @Test
    fun `a face can be wanted back after the server let go of it`() {
        val undo = checkNotNull(changes.enqueue(FaceChange.Dismiss(faceOf(30).face.key)))
        sent()
        sync(page(tombstones = listOf(gone("face", id(30)))))
        assertEquals(0L, leftovers())

        changes.enqueue(undo)
        assertEquals("Ada", faceOf(30).person?.name)
        sent()
        sync(page())
        assertEquals("the server had another face there by now", emptyList<SeenFace>(), faces())
        assertEquals(0L, leftovers())
    }

    @Test
    fun `a face wanted back in another picture waits for the server to say where it is`() {
        val face = faces(2).single { it.id == id(31) }
        val undo = checkNotNull(changes.enqueue(FaceChange.Dismiss(face.face.key)))
        sent()
        sync(
            page(
                assets = listOf(asset(2, edit = edit(rendering = 0x901))),
                tombstones = listOf(gone("face", id(31))),
            ),
        )
        changes.enqueue(undo)
        assertNull(faces(2).single { it.id == id(31) }.place)
    }

    @Test
    fun `the server refuses what is so already, which is done`() {
        add()
        assertNull("added when the command first arrived", refuse("face_exists"))
        changes.enqueue(FaceChange.Dismiss(faceOf(30).face.key))
        assertNull("somebody else said so, too", refuse("faces_not_found"))
        assertEquals(1, faces().size)
    }

    @Test
    fun `a marked face waits through a resync`() {
        add(Whose.Of(id(20)))
        mirror.beginResync()
        sync(
            page(
                libraries = listOf(library()),
                assets = listOf(asset(1)),
                people = listOf(person(20, name = "Ada")),
                faces = listOf(face(30, asset = 1, person = 20)),
            ),
        )
        assertEquals(place to "Ada", added().let { it.place to it.person?.name })
    }

    @Test
    fun `a marked face goes with its photo`() {
        add()
        sync(page(tombstones = listOf(gone("asset", id(1)))))
        assertEquals("asset_not_found", refuse("asset_not_found")?.code)
        assertEquals(0L, leftovers())
    }

    @Test
    fun `a photo tells which picture of its edit it shows`() {
        fun geometry() = database.look { readAsset(it, photo(2)) }?.geometry
        assertEquals(drawn, geometry())
        sync(page(assets = listOf(asset(2, edit = edit(state = "pending")))))
        assertNull("not drawn yet", geometry())
        sync(page(assets = listOf(asset(2, edit = edit(rendering = 0x901)))))
        assertEquals(id(0x901), geometry())
        sync(page(assets = listOf(asset(2))))
        assertNull(geometry())
    }
}
