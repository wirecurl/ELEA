package elea.store

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The stars and keywords of photos, from the server and on the way to it. */
class PhotoLabelsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var changes: Changes

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        changes = Changes(database)
    }

    @After
    fun close() = database.close()

    private fun sync(vararg assets: String) =
        Mirror(database).apply(parsed(page(assets.toList(), listOf(library()))), changes.beginSync())

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun labels(number: Int) = database.look { readAsset(it, key(number)) }?.labels

    private fun sent(): List<JsonElement> =
        generateSequence { changes.next() }.onEach { changes.sent(it.id) }.map { it.command() }.toList()

    private fun command(
        type: String,
        what: String,
    ) = Json.parseToJsonElement("""{"type":"$type","assetIds":["${id(1)}"],$what}""")

    @Test
    fun `stars show at once and stay until a sync brings them`() {
        sync(asset(1, rating = 2), asset(2))
        assertEquals(PhotoLabels(2), labels(1))
        assertEquals(PhotoLabels(), labels(2))

        assertTrue(changes.rate(key(1), 5))
        assertFalse("it has them already", changes.rate(key(1), 5))
        assertEquals(5, labels(1)?.stars)
        assertTrue(changes.rate(key(1), null))
        assertNull(labels(1)?.stars)
        assertFalse(changes.rate(key(2), null))
        assertEquals(listOf(command("setRating", """"rating":5"""), command("setRating", """"rating":null""")), sent())

        assertNull("before a sync brings it", labels(1)?.stars)
        sync(asset(1, rating = 3))
        assertEquals("somebody else had the last word", 3, labels(1)?.stars)
    }

    @Test
    fun `keywords are given and taken away one by one, whatever others do meanwhile`() {
        sync(asset(1, keywords = listOf("See", "Zoo")))
        assertTrue(changes.label(key(1), "Berg", belongs = true))
        assertFalse("there is one, spelled otherwise", changes.label(key(1), "SEE", belongs = true))
        assertTrue(changes.label(key(1), "zoo", belongs = false))
        assertFalse(changes.label(key(1), "Zoo", belongs = false))
        assertEquals(listOf("Berg", "See"), labels(1)?.keywords)

        sync(asset(1, keywords = listOf("Affe", "See", "Zoo")))
        assertEquals("a page that was on its way", listOf("Affe", "Berg", "See"), labels(1)?.keywords)
        val expected =
            listOf(command("changeKeywords", """"add":["Berg"]"""), command("changeKeywords", """"remove":["zoo"]"""))
        assertEquals(expected, sent())
        sync(asset(1, keywords = listOf("Affe", "Berg", "See")))
        assertEquals(listOf("Affe", "Berg", "See"), labels(1)?.keywords)
        assertEquals("nothing is left on top", 0, database.look { it.query("SELECT 1 FROM changes") {} }.size)
    }

    @Test
    fun `what the server refuses goes again`() {
        sync(asset(1, rating = 1, keywords = listOf("See")))
        changes.rate(key(1), 4)
        changes.label(key(1), "Zoo", belongs = true)
        repeat(2) { assertNotNull(changes.refused(checkNotNull(changes.next()), "invalid_request")) }
        assertEquals(PhotoLabels(1, listOf("See")), labels(1))
    }

    @Test
    fun `the keywords to choose from are those of the library, the usual ones first`() {
        sync(
            asset(1, keywords = listOf("Berg", "See")),
            asset(2, keywords = listOf("see")),
            asset(3, keywords = listOf("Zoo"), archived = true),
        )
        changes.label(key(2), "Boot", belongs = true)
        val read = database.look(::readKeywords)
        assertEquals("See", read.first())
        assertEquals(setOf("Berg", "Boot"), read.drop(1).toSet())
    }

    @Test
    fun `a server from before tells of neither`() {
        sync(asset(1, keywords = null))
        assertFalse(database.look(::tellsLabels))
        assertNull(labels(1))
        sync(asset(2))
        assertTrue(database.look(::tellsLabels))
        assertEquals(PhotoLabels(), labels(1))
    }

    @Test
    fun `only a photo with neither is empty`() {
        assertTrue(PhotoLabels().isEmpty)
        assertFalse(PhotoLabels(stars = 1).isEmpty)
        assertFalse(PhotoLabels(keywords = listOf("See")).isEmpty)
    }

    @Test
    fun `what is typed becomes a keyword as the server keeps it`() {
        assertEquals("Am See", keywordOf("  Am \n See "))
        assertEquals("Käse", keywordOf("Käse"))
        assertEquals("ü".repeat(100), keywordOf("ü".repeat(100)))
        listOf("", "  ", "ü".repeat(101), "a\u0007b").forEach { assertNull(keywordOf(it)) }
        assertTrue(isSameKeyword("CAFÉ", "café"))
        assertFalse(isSameKeyword("Bär", "Bar"))
    }
}
