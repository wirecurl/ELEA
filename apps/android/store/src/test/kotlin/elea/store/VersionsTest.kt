package elea.store

import elea.core.PhotoEdit
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The versions of a photo, as the queue shows them and against what the server says meanwhile. */
class VersionsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var mirror: Mirror
    private lateinit var changes: Changes

    @Before
    fun open() {
        begin()
        sync(photo(turned = 1), asset(2), asset(3, kind = "video"), asset(4, trashedAt = "2024-06-01T00:00:00Z"))
    }

    @After
    fun close() = database.close()

    private fun begin() {
        database = Database(folder.root.resolve("library.sqlite"))
        mirror = Mirror(database)
        changes = Changes(database)
    }

    private fun sync(vararg assets: String) =
        mirror.apply(parsed(page(libraries = listOf(library()), assets = assets.asList())), changes.beginSync())

    /** The photo numbered 1, turned by so many quarters, and by how many it is in each of its versions. */
    private fun photo(
        turned: Int,
        vararg versions: Pair<String, Int>,
    ) = asset(
        1,
        edit = if (turned == 0) null else edit(settings = settings(quarterTurns = turned)),
        versions = versions.map { (name, turns) -> version(name, settings(quarterTurns = turns)) },
    )

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun versions(number: Int = 1) = database.look { readVersions(it, key(number), WritingPainter::isSame) }

    /** The versions of the photo with the quarters each is turned by. */
    private fun named() = versions().map { it.name to it.state.edit.quarterTurns }

    private fun shown() = versions().singleOrNull { it.isShown }?.name

    private fun turned(quarters: Int) = PhotoState(PhotoEdit(quarterTurns = quarters), "{}")

    private fun keep(
        name: String,
        quarters: Int? = null,
    ) = changes.enqueue(VersionChange.Keep(name, quarters?.let(::turned)), key(1))

    private fun rename(
        from: String,
        to: String,
    ) = changes.enqueue(VersionChange.Rename(from, to), key(1))

    private fun drop(name: String) = changes.enqueue(VersionChange.Drop(name), key(1))

    private fun save(
        quarters: Int,
        name: String,
        earlier: String? = null,
    ) = changes.enqueue(
        EditChange.Set(PhotoEdit(quarterTurns = quarters), "{}", keep = VersionNames(name, earlier)),
        longArrayOf(key(1)),
    )

    private fun next() = checkNotNull(changes.next())

    /** The next command without the settings it is about, which goes to the server. */
    private fun sent(): String {
        val next = next()
        changes.sent(next.id)
        return JsonObject(next.command() - setOf("edit", "steps", "assetId")).toString()
    }

    private fun impossible(change: () -> Unit) = assertThrows(Impossible::class.java) { change() }.code

    @Test
    fun `versions come with the photo, in the order of the server, and go with it`() {
        val style = """{"adjustments":{"contrast":20},"strength":50.0}"""
        val lit = settings(more = ""","adjustments":{"contrast":10.0}""")
        sync(asset(1, edit = edit(), versions = listOf(version("b"), version("a", lit, style))))
        assertEquals(listOf("b" to true, "a" to false), versions().map { it.name to it.isShown })
        assertEquals("""{"adjustments":{"contrast":10.0},"style":$style}""", versions()[1].state.colour)

        sync(photo(turned = 1))
        assertEquals("left out for none", emptyList<PhotoVersion>(), versions())
    }

    @Test
    fun `a video, a photo in the trash and one that is gone have none to change`() {
        assertEquals(emptyList<PhotoVersion>(), versions(3))
        for (number in listOf(3, 4)) {
            assertFalse(changes.enqueue(VersionChange.Keep("a", turned(1)), key(number)))
            assertFalse(changes.enqueue(VersionChange.Rename("a", "b"), key(number)))
        }
        assertFalse(changes.enqueue(VersionChange.Drop("a"), 99))
        assertEquals(0, changes.waiting())
    }

    @Test
    fun `what is done to versions shows at once and goes to the server in order`() {
        assertTrue(keep("a"))
        assertEquals(listOf("a" to 1), named())
        assertEquals("a", shown())
        assertTrue(keep("b", 2))
        assertTrue(rename("a", "c"))
        assertTrue(drop("b"))
        assertEquals(listOf("c" to 1), named())

        assertEquals("""{"type":"keepPhotoVersion","name":"a"}""", sent())
        assertEquals("""{"type":"keepPhotoVersion","name":"b"}""", sent())
        assertEquals("""{"type":"renamePhotoVersion","from":"a","to":"c"}""", sent())
        assertEquals("""{"type":"dropPhotoVersion","name":"b"}""", sent())
        assertNull(changes.next())
        assertEquals("until the server tells it", listOf("c" to 1), named())

        sync(photo(turned = 1, "c" to 1))
        assertEquals(listOf("c" to 1), named())
        assertEquals("nothing of it is left", 0L, count("changes") + count("change_versions"))
    }

    private fun count(table: String) =
        database.look { it.query("SELECT count(*) FROM $table") { row -> row.getLong(0) }.single() }

    @Test
    fun `a state that is kept is sent with its settings and its style`() {
        val style = """{"adjustments":{"contrast":20},"strength":50.0}"""
        val lit = settings(more = ""","adjustments":{"contrast":10.0},"glow":2""")
        sync(asset(1, edit = edit(settings = lit, style = style)))
        keep("mine")
        assertEquals(
            "with what only a later app knows",
            Json.parseToJsonElement(
                """{"type":"keepPhotoVersion","assetId":"${id(1)}","name":"mine","edit":$lit,"style":$style}""",
            ),
            next().command(),
        )
        assertEquals("mine" to false, versions().single().let { it.name to it.state.isKnown })
        assertTrue(versions().single().isShown)
    }

    @Test
    fun `a state has one name and a name one state`() {
        sync(photo(turned = 1, "a" to 1, "b" to 2))
        assertFalse("it has it", keep("a"))
        assertTrue(keep("c"))
        assertEquals("in its place", listOf("c" to 1, "b" to 2), named())
        assertTrue(keep("b", 3))
        assertEquals("the latest counts", listOf("c" to 1, "b" to 3), named())
    }

    @Test
    fun `what the server would refuse is not queued`() {
        sync(photo(turned = 1, *Array(MAX_VERSIONS) { "v$it" to if (it == 0) 2 else -it }))
        // Beside one another, whatever their numbers mean.
        assertEquals(MAX_VERSIONS, versions().size)
        assertEquals("too_many_versions", impossible { keep("one more") })
        assertTrue("it takes the place of another", keep("v3"))
        assertEquals("version_not_found", impossible { rename("gone", "a") })
        assertEquals("version_exists", impossible { rename("v1", "v2") })
        assertFalse(rename("v1", "v1"))
        assertFalse("nobody misses it", drop("gone"))
        assertEquals("the original needs none", "version_not_found", impossible { keep("a", 0) })
        assertEquals(1, changes.waiting())
    }

    @Test
    fun `an app that is ended with changes waiting goes on with them`() {
        save(2, "a", earlier = "Version 1")
        rename("a", "b")
        val command = next().commandId
        database.close()
        begin()
        assertEquals(listOf("b" to 2, "Version 1" to 1), named())
        assertEquals("b", shown())
        assertEquals(command, next().commandId)
        assertEquals("""{"type":"setPhotoEdit","keep":{"name":"a","earlier":"Version 1"}}""", sent())
        assertEquals("""{"type":"renamePhotoVersion","from":"a","to":"b"}""", sent())
    }

    @Test
    fun `an edit is saved under a name, and what the photo showed before under another`() {
        save(2, "a", earlier = "Version 1")
        assertEquals(listOf("a" to 2, "Version 1" to 1), named())
        assertEquals("""{"type":"setPhotoEdit","keep":{"name":"a","earlier":"Version 1"}}""", sent())
        save(3, "b", earlier = "Version 2")
        assertEquals("it has a name", """{"type":"setPhotoEdit","keep":{"name":"b"}}""", sent())
        assertEquals(listOf("a" to 2, "Version 1" to 1, "b" to 3), named())
        assertNotNull("nothing but the name is new", save(3, "c", earlier = "Version 3"))
        assertEquals("""{"type":"setPhotoEdit","keep":{"name":"c"}}""", sent())
        assertEquals(listOf("a" to 2, "Version 1" to 1, "c" to 3), named())
    }

    @Test
    fun `the original is not kept before or after an edit`() {
        sync(photo(turned = 0))
        save(1, "a", earlier = "Version 1")
        assertEquals("""{"type":"setPhotoEdit","keep":{"name":"a"}}""", sent())
        assertEquals(listOf("a" to 1), named())
        save(0, "b")
        assertEquals("""{"type":"setPhotoEdit"}""", sent())
        assertEquals(listOf("a" to 1), named())
        assertNull(shown())
    }

    @Test
    fun `undoing a save takes its names back and returns those it took`() {
        sync(photo(turned = 1, "a" to 3, "mine" to 2))
        val undo = checkNotNull(save(2, "a", earlier = "Version 1"))
        assertEquals("one took the name of the other", listOf("a" to 2, "Version 1" to 1), named())
        changes.enqueue(undo)
        assertEquals(setOf("a" to 3, "mine" to 2), named().toSet())
        assertNull(shown())
        sent()
        assertEquals("""{"type":"undoPhotoEdit"""", sent().take(23))
        sync(photo(turned = 1, "a" to 3, "mine" to 2))
        assertEquals(listOf("a" to 3, "mine" to 2), named())
    }

    @Test
    fun `undoing a save leaves names that were changed since`() {
        sync(photo(turned = 1, "a" to 3))
        val undo = checkNotNull(save(2, "a", earlier = "Version 1"))
        rename("a", "b")
        keep("Version 1", 3)
        changes.enqueue(undo)
        assertEquals(
            "the name it took is not free for one that has another",
            listOf("Version 1" to 3, "b" to 2),
            named(),
        )
    }

    @Test
    fun `undoing a save takes its names back also when the photo was edited since`() {
        val undo = checkNotNull(save(2, "a", earlier = "Version 1"))
        changes.enqueue(EditChange.Turn(1), longArrayOf(key(1)))
        changes.enqueue(undo)
        assertEquals(emptyList<Pair<String, Int>>(), named())
        val edit = database.look { readAsset(it, key(1)) }?.edit
        assertEquals("the later edit stays", 3, edit?.settings?.quarterTurns)

        // The server has all of it, and the phone forgets what it did itself.
        repeat(3) { sent() }
        sync(photo(turned = 3))
        assertEquals(0L, count("changes") + count("change_versions"))
    }

    @Test
    fun `a name the server refuses is gone, and what else was saved stays`() {
        save(2, "a", earlier = "Version 1")
        val change = next()
        assertEquals("tooManyVersions", changes.sentUnnamed(change, "tooManyVersions", 7)?.code)
        assertNull("it is not sent again", changes.next())
        assertEquals(emptyList<Pair<String, Int>>(), named())
        assertEquals(
            2,
            database
                .look { readAsset(it, key(1)) }
                ?.edit
                ?.settings
                ?.quarterTurns,
        )

        val undone = checkNotNull(save(3, "b"))
        changes.enqueue(undone)
        assertNull("nobody wants to know", changes.sentUnnamed(next(), "tooManyVersions", 8))
    }

    @Test
    fun `an edit the server refuses takes its names along`() {
        save(2, "a", earlier = "Version 1")
        assertEquals("invalid_edit" to true, changes.refused(next(), "invalid_edit")?.let { it.code to it.isEdit })
        assertEquals(emptyList<Pair<String, Int>>(), named())
        assertEquals(0L, count("change_versions"))
    }

    @Test
    fun `a version that was dropped elsewhere meanwhile is gone`() {
        sync(photo(turned = 1, "a" to 1, "b" to 2))
        drop("a")
        rename("b", "c")
        sync(photo(turned = 1))
        assertEquals("before the server says no", emptyList<Pair<String, Int>>(), named())
        assertNull("it is as wished", changes.refused(next(), "version_not_found"))
        assertEquals("version_not_found", changes.refused(sentAfter("renamePhotoVersion"), "version_not_found")?.code)
    }

    /** The next change, which has to be of this [type]; the one before was settled as if the server had taken it. */
    private fun sentAfter(type: String) =
        next().also {
            assertEquals(
                type,
                it
                    .command()
                    .getValue("type")
                    .jsonPrimitive.content,
            )
        }

    @Test
    fun `a name somebody else gave meanwhile stays with their state`() {
        sync(photo(turned = 1, "a" to 1))
        rename("a", "b")
        sync(photo(turned = 1, "a" to 1, "b" to 2))
        assertEquals(listOf("a" to 1, "b" to 2), named())
        assertEquals("version_exists", changes.refused(next(), "version_exists")?.code)
        assertEquals(0, changes.waiting())
    }

    @Test
    fun `a photo that left the library while a change waits is not told about`() {
        for (change in listOf(VersionChange.Keep("b"), VersionChange.Rename("a", "b"), VersionChange.Drop("a"))) {
            sync(photo(turned = 1, "a" to 1))
            assertTrue(changes.enqueue(change, key(1)))
            mirror.apply(parsed(page(tombstones = listOf("""{"kind":"asset","id":"${id(1)}"}"""))), changes.beginSync())
            assertNull(changes.refused(next(), ASSETS_NOT_FOUND, listOf(id(1))))
            assertEquals(0L, count("change_versions"))
        }
    }

    @Test
    fun `states of a later app are told apart by all that is in them`() {
        val glowing = List(2) { settings(quarterTurns = 1, more = ""","glow":${it + 1}""") }
        sync(asset(1, edit = edit(settings = glowing[1]), versions = glowing.mapIndexed { i, it -> version("$i", it) }))
        assertEquals("1", shown())
        assertEquals(listOf(false, false), versions().map { it.state.isKnown })
        assertTrue(rename("0", "zero"))
        assertTrue(drop("1"))
        assertEquals(listOf("zero"), versions().map { it.name })
        sent()
        assertEquals("""{"type":"dropPhotoVersion","name":"1"}""", sent())
    }

    @Test
    fun `the table of the look in a version is not cleared away`() {
        val (used, unused) = listOf("ab".repeat(32), "cd".repeat(32))
        val look = settings(more = ""","adjustments":{"look":{"name":"Fjord","lut":"$used","strength":50.0}}""")
        sync(asset(1, versions = listOf(version("a", look))))
        database.write { store -> listOf(used, unused).forEach { keepTable(store, it, byteArrayOf(1)) } }
        val presets = """[{"id":"${id(9)}","name":"x","adjustments":{}}]"""
        database.write { keepPresets(it, presets) }
        assertNotNull(database.look { readTable(it, used) })
        assertNull(database.look { readTable(it, unused) })
    }

    @Test
    fun `a state is what it is however it was made`() {
        val state = PhotoState(PhotoEdit(quarterTurns = 1), "{}")
        assertEquals(state, turned(1))
        assertEquals(state.hashCode(), turned(1).hashCode())
        assertTrue(PhotoState.ORIGINAL.isOriginal)
        assertFalse(state.isOriginal)
        assertEquals(
            1,
            Json
                .parseToJsonElement(state.text)
                .jsonObject["quarterTurns"]
                ?.jsonPrimitive
                ?.content
                ?.toInt(),
        )
    }
}
