package elea.store

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class PeopleTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
    }

    @After
    fun close() = database.close()

    private fun apply(
        assets: List<String> = emptyList(),
        people: List<String> = emptyList(),
        faces: List<String> = emptyList(),
        libraries: List<String> = listOf(library(), library(SHARED, "shared")),
        stacks: List<String> = emptyList(),
        hasMore: Boolean = false,
    ) = Mirror(database).apply(
        parsed(
            page(
                libraries = libraries,
                assets = assets,
                people = people,
                faces = faces,
                stacks = stacks,
                hasMore = hasMore,
            ),
        ),
        sync = 1,
    )

    private fun people(scope: Scope = Scope.ALL) = database.scan { readPeople(it, scope) }

    private fun counts(scope: Scope = Scope.ALL) = people(scope).all.map { number(it.person.id) to it.count }

    private fun number(id: String) = id.takeLast(4).toInt(16)

    private fun faceNumber(face: Face?) =
        face?.let { shown -> number(checkNotNull(database.look { readFace(it, shown.key) }).first) }

    private fun shown(
        vararg people: Int,
        view: TimelineView = TimelineView.LIBRARY,
        place: Long? = null,
    ): List<Pair<Int, Int>> {
        val subject = Subject(place, people.map(::id))
        val timeline = database.scan { readTimeline(it, view, subject = subject) }
        return (0 until timeline.size).map { number(idOf(timeline.key(it))) to timeline.photos(it) }
    }

    private fun idOf(key: Long) =
        database.look { it.query("SELECT id FROM assets WHERE key = ?", key) { row -> row.getText(0) } }.single()

    private fun keyOf(asset: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(asset)) { row -> row.getLong(0) } }.single()

    @Test
    fun `those with a name come first, then those in the most photos`() {
        apply(
            assets = (1..4).map { asset(it) },
            people =
                listOf(
                    person(20),
                    person(21, name = "Ada"),
                    person(22, name = "Bo"),
                    person(23),
                    person(24),
                    person(25, name = "Cy"),
                    person(26, hidden = true),
                ),
            faces =
                listOf(
                    face(30, asset = 1, person = 20),
                    face(31, asset = 1, person = 21),
                    face(32, asset = 1, person = 22),
                    face(33, asset = 2, person = 22),
                    face(34, asset = 1, person = 23),
                    face(35, asset = 2, person = 23),
                    face(36, asset = 3, person = 23),
                    face(37, asset = 4, person = 26),
                    face(38, asset = 4),
                ),
        )
        assertEquals(
            "without a photo only those with a name",
            listOf(22 to 2, 21 to 1, 25 to 0, 23 to 3, 20 to 1, 26 to 1),
            counts(),
        )
        assertEquals(
            listOf(false, true),
            listOf(20, 26).map { number ->
                people()
                    .all
                    .first { number(it.person.id) == number }
                    .person.isHidden
            },
        )
    }

    @Test
    fun `counts photos as the library shows them`() {
        apply(
            assets =
                listOf(
                    asset(1, stack = 9),
                    asset(2, stack = 9),
                    asset(3),
                    asset(4, archived = true),
                    asset(5, trashedAt = "2024-06-02T00:00:00Z"),
                ),
            stacks = listOf(stack(9, keyAsset = 1)),
            people = listOf(person(20, name = "Ada")),
            faces = (1..5).map { face(30 + it, asset = it, person = 20) } + face(39, asset = 3, person = 20),
        )
        assertEquals("a stack is one, and so is a photo with two of their faces", listOf(20 to 2), counts())
        assertEquals(listOf(3 to 1, 1 to 2), shown(20).sortedByDescending { it.first })
    }

    @Test
    fun `the libraries never have people in common`() {
        apply(
            assets = listOf(asset(1), asset(2, library = SHARED)),
            people = listOf(person(20, name = "Ada"), person(21, name = "Ada", library = SHARED)),
            faces = listOf(face(30, asset = 1, person = 20), face(31, asset = 2, person = 21)),
        )
        assertEquals(listOf(20 to 1, 21 to 1), counts())
        assertEquals(listOf(20 to 1), counts(Scope.PERSONAL))
        assertEquals(listOf(21 to 1), counts(Scope.SHARED))
        assertEquals(listOf(false, true), people().all.map { it.person.isShared })

        // Moved on this phone, which the server does not know yet: over there it shows nobody of here.
        Changes(database).enqueue(Change.SHARE, longArrayOf(keyOf(1)))
        assertEquals(listOf(21 to 1, 20 to 0), counts())
        assertEquals(emptyList<Pair<Int, Int>>(), shown(20))
        assertEquals(listOf(2 to 1), shown(21))
        assertNull(database.look { readFaces(it, keyOf(1)) }.single().person)
        assertNull(database.look { readPerson(it, id(20)) }?.face)
    }

    @Test
    fun `without a shared library nobody is of it`() {
        apply(
            assets = listOf(asset(1)),
            people = listOf(person(20, name = "Ada")),
            faces = listOf(face(30, asset = 1, person = 20)),
            libraries = listOf(library()),
        )
        assertEquals(listOf(1, 1, 0), listOf(Scope.ALL, Scope.PERSONAL, Scope.SHARED).map { people(it).all.size })
        assertEquals(
            false,
            people()
                .all
                .single()
                .person.isShared,
        )
    }

    @Test
    fun `the chosen face stands for a person while it is theirs, else the largest`() {
        val faces =
            listOf(
                face(30, asset = 1, person = 20, size = 0.1),
                face(31, asset = 2, person = 20, size = 0.3),
                face(32, asset = 3, person = 20, size = 0.5),
            )
        val assets = listOf(asset(1), asset(2), asset(3, trashedAt = "2024-06-02T00:00:00Z"))

        fun face() = faceNumber(database.look { readPerson(it, id(20)) }?.face)

        apply(assets = assets, people = listOf(person(20, cover = 30)), faces = faces)
        assertEquals(30, face())
        apply(faces = listOf(face(30, asset = 1)))
        assertEquals("never one in the trash", 31, face())
        apply(faces = listOf(face(31, asset = 2)))
        assertNull(face())
        assertNull(database.look { readPerson(it, id(21)) })
    }

    @Test
    fun `any face outside the trash can stand for a person, the largest first`() {
        apply(
            assets = listOf(asset(1), asset(2, trashedAt = "2024-06-02T00:00:00Z"), asset(3, archived = true)),
            people = listOf(person(20), person(21)),
            faces =
                listOf(
                    face(30, asset = 1, person = 20, size = 0.1),
                    face(31, asset = 2, person = 20, size = 0.5),
                    face(32, asset = 3, person = 20, size = 0.3),
                    face(33, asset = 1, person = 21, size = 0.4),
                    face(34, asset = 1, size = 0.4),
                ),
        )
        assertEquals(listOf(32, 30), database.look { readFacesOf(it, id(20)) }.map(::faceNumber))
        assertEquals(emptyList<Face>(), database.look { readFacesOf(it, id(22)) })
    }

    @Test
    fun `a face has another version once its picture changes`() {
        fun version() = database.look { readFaces(it, keyOf(1)) }.single().face

        apply(assets = listOf(asset(1)), faces = listOf(face(30, asset = 1)))
        val first = version()
        apply(faces = listOf(face(30, asset = 1, person = 20)))
        assertEquals("not for another person", first, version())
        apply(faces = listOf(face(30, asset = 1, left = 0.3)))
        val moved = version()
        assertNotEquals(first.version, moved.version)
        assertEquals("but the same key", first.key, moved.key)
        apply(assets = listOf(asset(1, thumbhash = "AQID")))
        assertNotEquals(moved.version, version().version)
    }

    @Test
    fun `a photo lists its faces, known ones first, then from left to right`() {
        apply(
            assets = listOf(asset(1), asset(2)),
            people = listOf(person(20), person(21, name = "Ada")),
            faces =
                listOf(
                    face(30, asset = 1, person = 20, left = 0.6),
                    face(31, asset = 1, left = 0.1),
                    face(32, asset = 1, person = 21, left = 0.8),
                    face(33, asset = 1, person = 29, left = 0.7),
                    face(34, asset = 2),
                ),
        )
        val faces = database.look { readFaces(it, keyOf(1)) }
        assertEquals(listOf(32, 31, 30, 33), faces.map { number(it.id) })
        assertEquals(listOf("Ada", null, null, null), faces.map { it.person?.name })
        assertEquals(
            "whom the store does not know is nobody",
            listOf(21, null, 20, null),
            faces.map { it.person?.let { person -> number(person.id) } },
        )
        assertEquals(emptyList<SeenFace>(), database.look { readFaces(it, key = -1) })
    }

    @Test
    fun `a stack stands as the photo with the person`() {
        apply(
            assets =
                listOf(
                    asset(1, stack = 9, taken = "2024-05-01T12:00:00"),
                    asset(2, stack = 9, taken = "2024-05-01T12:00:01"),
                    asset(3, stack = 9, taken = "2024-05-01T12:00:02"),
                    asset(4, archived = true),
                ),
            stacks = listOf(stack(9, keyAsset = 1)),
            people = listOf(person(20), person(21)),
            faces =
                listOf(
                    face(30, asset = 2, person = 20),
                    face(31, asset = 3, person = 20),
                    face(32, asset = 1, person = 21),
                    face(33, asset = 4, person = 20),
                ),
        )
        assertEquals(listOf(2 to 2), shown(20))
        assertEquals(listOf(1 to 1), shown(21))
        assertEquals(listOf(4 to 1), shown(20, view = TimelineView.ARCHIVE))

        val subject = Subject(people = listOf(id(20)))
        val stack = checkNotNull(database.look { readStack(it, keyOf(3), TimelineView.LIBRARY, Scope.ALL, subject) })
        assertEquals(listOf(2, 3), (0..1).map { number(idOf(stack.photos.key(it))) })
        assertNull("the key photo shows somebody else", stack.keyPhoto)
        val all =
            database.look { readWithStacks(it, longArrayOf(keyOf(2)), TimelineView.LIBRARY, Scope.ALL, subject) }
        assertEquals(2, all.size)
    }

    @Test
    fun `several people and a place narrow together`() {
        apply(
            assets = listOf(asset(1, city = "Bonn"), asset(2, city = "Köln"), asset(3, city = "Bonn")),
            people = listOf(person(20), person(21)),
            faces =
                listOf(
                    face(30, asset = 1, person = 20),
                    face(31, asset = 1, person = 21),
                    face(32, asset = 2, person = 20),
                    face(33, asset = 2, person = 21),
                    face(34, asset = 3, person = 20),
                    face(35, asset = 3, person = 20),
                ),
        )
        assertEquals(setOf(1, 2), shown(20, 21).map { it.first }.toSet())
        assertEquals(listOf(1 to 1), shown(20, 21, place = placeOf("Bonn")))
        assertEquals("nobody the store does not know", emptyList<Pair<Int, Int>>(), shown(20, 29))
    }

    @Test
    fun `a photo in both libraries shows for a person of either`() {
        val file = "ab".repeat(32)
        apply(
            assets = listOf(asset(1, sha256 = file), asset(2, sha256 = file, library = SHARED)),
            people = listOf(person(20), person(21, library = SHARED)),
            faces = listOf(face(30, asset = 1, person = 20), face(31, asset = 2, person = 21)),
        )
        assertEquals(listOf(1 to 1), shown(20))
        assertEquals(listOf(2 to 1), shown(21))
    }

    @Test
    fun `tells people who are not there from those not here yet`() {
        assertEquals(People(emptyList(), complete = false, findsFaces = null), people())
        apply(hasMore = true)
        assertEquals(false, people().complete)
        apply()
        assertEquals(People(emptyList(), complete = true, findsFaces = null), people())

        assertTrue(database.write { keepFindsFaces(it, finds = false) })
        assertEquals(false, people().findsFaces)
        assertEquals("no news", false, database.write { keepFindsFaces(it, finds = false) })
        assertTrue(database.write { keepFindsFaces(it, finds = true) })
        assertEquals(true, people().findsFaces)

        Mirror(database).beginResync()
        assertEquals(false, people().complete)
    }
}
