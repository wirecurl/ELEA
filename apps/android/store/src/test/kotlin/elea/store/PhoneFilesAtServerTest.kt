package elea.store

import androidx.sqlite.execSQL
import elea.core.ApiException
import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import elea.media.FileHash
import elea.media.hashed
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.IOException
import kotlin.time.Duration.Companion.minutes
import kotlin.time.TestTimeSource

/** Files of the phone whose photos the user hides on the server. */
class PhoneFilesAtServerTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val media = FakePhone(Clock())
    private val time = TestTimeSource()
    private lateinit var database: Database
    private lateinit var phone: Phone
    private lateinit var files: PhoneFilesAtServer

    /** What the server says it has, or that it cannot be reached. */
    private var server: Set<String>? = emptySet()
    private val asked = ArrayList<Set<String>>()

    /** What the next sync brings, which comes when the store is to be brought up to date. */
    private var coming: String? = null
    private var refreshes = 0
    private var changes = 0

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        phone = Phone(database, MutableStateFlow(0L), {})
        start()
        sync(page(libraries = listOf(library())))
    }

    @After
    fun close() = database.close()

    /** As when the app starts. */
    private fun start() {
        files =
            PhoneFilesAtServer(
                database,
                { hashes ->
                    asked += hashes.toSet()
                    server?.let { had -> hashes.filterTo(HashSet()) { it in had } }
                        ?: throw ApiException.Unreachable(IOException("offline"))
                },
                {
                    refreshes++
                    coming?.let { sync(it) }
                    coming = null
                },
                { changes++ },
                time,
            )
    }

    private fun sync(page: String) = Mirror(database).apply(parsed(page), sync = 1)

    private fun hash(text: String) = text.byteInputStream().hashed { }.sha256

    private fun photo(
        number: Int,
        text: String,
    ) = asset(number, resources = listOf(resource(number + 0x1000, sha256 = hash(text), size = text.length)))

    /** Files whose content the phone has read. */
    private fun add(vararg texts: String) =
        runBlocking {
            val keys = texts.map { media.add("$it.jpg", it.toByteArray()) }
            phone.update(media, setOf(CAMERA_FOLDER))
            phone.learn(
                keys.zip(texts).map { (key, text) ->
                    FileHash(key, text.length.toLong(), media.modifiedSeconds(key), hash(text), Long.MAX_VALUE)
                },
            )
        }

    private fun settle(vararg backedUp: String) =
        runBlocking {
            val had = backedUp.map(::hash)
            files.settle { hashes -> hashes.filterTo(HashSet()) { it in had } }
        }

    /** The files that stand in the library as only on the phone, by their text. */
    private fun shown() =
        database.scan { connection ->
            val timeline = readTimeline(connection, TimelineView.LIBRARY)
            (0 until timeline.size)
                .filter(timeline::isOnlyOnPhone)
                .flatMap { at ->
                    connection.query("SELECT name FROM phone_files WHERE key = ?", timeline.key(at)) { it.getText(0) }
                }.map { it.removeSuffix(".jpg") }
                .sorted()
        }

    private fun gone(number: Int) = sync(page(tombstones = listOf(gone("asset", id(number)))))

    @Test
    fun `the file of a hidden photo is no entry of its own, not for a moment either`() {
        add("one", "three")
        sync(page(assets = listOf(photo(1, "one"))))
        server = setOf(hash("one"))

        gone(1)
        assertEquals("before the server was asked", listOf("three"), shown())
        settle()
        assertEquals(listOf("three"), shown())
        assertEquals("only about what it had", listOf(setOf(hash("one"))), asked)
    }

    @Test
    fun `the file of a photo that was deleted for good is only on the phone again`() {
        add("one")
        sync(page(assets = listOf(photo(1, "one"))))
        gone(1)
        settle()
        assertEquals(listOf("one"), shown())
        assertEquals("what is shown is read again", 1, changes)

        settle()
        assertEquals("and that is settled", 1, asked.size)
    }

    @Test
    fun `without the server it stays away, and the next sync asks again`() {
        add("one")
        sync(page(assets = listOf(photo(1, "one"))))
        gone(1)
        server = null
        settle()
        assertEquals(emptyList<String>(), shown())

        server = emptySet()
        settle()
        assertEquals(listOf("one"), shown())
    }

    @Test
    fun `a library that is read anew leaves them away as well`() {
        add("one")
        sync(page(assets = listOf(photo(1, "one"))))
        server = setOf(hash("one"))
        val mirror = Mirror(database)
        mirror.beginResync()
        mirror.apply(parsed(page(libraries = listOf(library()))), sync = 2)
        settle()
        assertEquals(emptyList<String>(), shown())
    }

    @Test
    fun `what the backup brought is an entry until the sync after says it is none of the library's`() {
        add("one", "three")
        server = setOf(hash("one"))
        settle("one")
        assertEquals("the sync may only be late", listOf("one", "three"), shown())
        assertEquals(1, refreshes)

        settle("one")
        assertEquals(listOf("three"), shown())
        assertEquals("nothing else to wait for", 1, refreshes)
        assertEquals("of what is only here it hears nothing", setOf(hash("one")), asked.flatten().toSet())
    }

    @Test
    fun `what the backup brought and the sync then brings is a photo of the library`() {
        add("one")
        server = setOf(hash("one"))
        coming = page(assets = listOf(photo(1, "one")))
        settle("one")
        settle("one")

        assertEquals(emptyList<String>(), shown())
        assertEquals(1, database.scan { readTimeline(it, TimelineView.LIBRARY) }.size)
        gone(1)
        assertEquals("hidden later on", emptyList<String>(), shown())
    }

    @Test
    fun `asks again once an hour whether a hidden photo was deleted meanwhile`() {
        add("one")
        sync(page(assets = listOf(photo(1, "one"))))
        server = setOf(hash("one"))
        gone(1)
        settle()
        settle()
        asked.clear()

        server = emptySet()
        time += 59.minutes
        settle()
        assertEquals(emptyList<Set<String>>(), asked)
        time += 2.minutes
        settle()
        assertEquals(listOf("one"), shown())
    }

    @Test
    fun `asks again when the app starts`() {
        add("one")
        sync(page(assets = listOf(photo(1, "one"))))
        server = setOf(hash("one"))
        gone(1)
        settle()
        server = emptySet()
        start()
        settle()
        assertEquals(listOf("one"), shown())
    }

    @Test
    fun `a photo shown again takes its file back`() {
        add("one")
        sync(page(assets = listOf(photo(1, "one"))))
        server = setOf(hash("one"))
        gone(1)
        settle()
        sync(page(assets = listOf(photo(1, "one"))))

        assertEquals(1, database.scan { readTimeline(it, TimelineView.LIBRARY) }.size)
        assertEquals(emptyList<String>(), shown())
        assertEquals(
            listOf(1L),
            database.look { it.query("SELECT count(asset_key) FROM phone_files") { row -> row.getLong(0) } },
        )
    }

    @Test
    fun `a hidden file that is edited on the phone is a photo of its own`() {
        val clock = Clock()
        add("one")
        sync(page(assets = listOf(photo(1, "one"))))
        server = setOf(hash("one"))
        gone(1)
        settle()
        media.change(media.key("one.jpg"), "edited".toByteArray(), modifiedSeconds = clock.millis / 1000 + 60)
        runBlocking { phone.update(media, setOf(CAMERA_FOLDER)) }
        assertEquals(listOf("one"), shown())
    }

    @Test
    fun `a store from before knows of no file whether the server has it`() {
        val old = folder.root.resolve("old.sqlite")
        Database(old, MIGRATIONS.dropLast(1)).use { store ->
            store.write {
                it.execSQL(
                    """
                    INSERT INTO phone_files (key, volume, media_id, is_video, mime_type, folder, name, stem, companion,
                        size, modified, generation, taken_at, time_read) VALUES (1, 'v', 1, 0, 'image/jpeg', 'f', 'a.jpg', 'a', 0,
                        1, 1, 1, 1, 1)
                    """,
                )
            }
        }
        Database(old).use { store ->
            assertEquals(
                listOf(AtServer.UNKNOWN.toLong()),
                store.look { it.query("SELECT at_server FROM phone_files") { row -> row.getLong(0) } },
            )
        }
    }
}
