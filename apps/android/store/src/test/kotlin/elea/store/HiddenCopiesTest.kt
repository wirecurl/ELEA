package elea.store

import elea.core.ApiException
import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.PRIMARY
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

/** The files of the phone's gallery with what its user hides. */
class HiddenCopiesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val media = FakePhone(Clock())
    private lateinit var database: Database
    private lateinit var phone: Phone

    /** What the server says it keeps, or that it cannot be reached. */
    private var server: Set<String>? = emptySet()
    private val asked = ArrayList<List<String>>()
    private val copies =
        HiddenCopies { hashes ->
            asked += hashes
            server?.let { kept -> hashes.filterTo(HashSet()) { it in kept } }
                ?: throw ApiException.Unreachable(IOException("offline"))
        }

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        phone = Phone(database, MutableStateFlow(0L), {})
    }

    @After
    fun close() = database.close()

    private fun hash(text: String) = text.byteInputStream().hashed { }.sha256

    private fun photo(
        number: Int,
        vararg files: String,
    ): String =
        asset(
            number,
            resources =
                files.mapIndexed { at, name ->
                    resource(
                        number + 0x1000 * (at + 1),
                        role = if (at == 0) "photo" else "live_video",
                        sha256 = hash(name),
                        size = name.length,
                    )
                },
        )

    private fun arrive(vararg assets: String) {
        Mirror(database).apply(parsed(page(assets = assets.toList(), libraries = listOf(library()))), sync = 1)
        runBlocking { phone.update(media, setOf(CAMERA_FOLDER, "Copies/")) }
    }

    /** What hiding the photo with this [number] says there is of it on the phone. */
    private fun hide(number: Int): List<HiddenCopy> {
        val key =
            database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }
        return checkNotNull(Changes(database).hide(key.toLongArray())).copies
    }

    private fun List<HiddenCopy>.keys() = map { it.media.key }

    private fun deletable(of: List<HiddenCopy>) = runBlocking { copies.deletable(media, of) }.map { it.key }

    @Test
    fun `every file with the photo is told, its clip and a copy of it too, but nothing else`() {
        val still = media.add("a.jpg")
        val clip = media.add("a.mov", kind = MediaKind.VIDEO)
        val copy = media.add("copy.jpg", bytes = "a.jpg".toByteArray(), folder = "Copies/")
        media.add("b.jpg")
        media.add("only here.jpg")
        arrive(photo(1, "a.jpg", "a.mov"), photo(2, "b.jpg"))

        assertEquals(setOf(still, clip, copy), hide(1).keys().toSet())
    }

    @Test
    fun `without a file on the phone there is none, nor on a card that was taken out`() {
        media.mounted = listOf(PRIMARY, "card")
        media.add("a.jpg", volume = "card")
        arrive(photo(1, "a.jpg"), photo(2, "b.jpg"))
        assertEquals(emptyList<MediaKey>(), hide(2).keys())

        media.mounted = listOf(PRIMARY)
        runBlocking { phone.update(media, setOf(CAMERA_FOLDER)) }
        assertEquals(emptyList<MediaKey>(), hide(1).keys())
    }

    @Test
    fun `only what the server says it keeps may go, and nothing while it cannot be asked`() {
        val a = media.add("a.jpg")
        media.add("a.mov", kind = MediaKind.VIDEO)
        arrive(photo(1, "a.jpg", "a.mov"))
        val hidden = hide(1)

        server = setOf(hash("a.jpg"))
        assertEquals(listOf(a), runBlocking { copies.safe(hidden) }.keys())
        assertEquals(listOf(a), deletable(hidden))
        server = null
        assertEquals(emptyList<MediaKey>(), runBlocking { copies.safe(hidden) }.keys())
        assertEquals(emptyList<MediaKey>(), deletable(hidden))
    }

    @Test
    fun `a file that is something else by now stays, and so does one that is gone`() {
        val (edited, gone, same) = listOf("a.jpg", "b.jpg", "c.jpg").map { media.add(it) }
        arrive(photo(1, "a.jpg"), photo(2, "b.jpg"), photo(3, "c.jpg"))
        val hidden = (1..3).flatMap(::hide)
        assertEquals(listOf(edited, gone, same), hidden.keys())
        server = hidden.mapTo(HashSet()) { it.sha256 }

        media.rot(edited, "other".toByteArray())
        media.delete(gone)
        assertEquals(listOf(same), deletable(hidden))
    }

    @Test
    fun `the server is asked for each content once, and for no more at a time than it takes`() {
        val many =
            (0..CONFIRMED_AT_ONCE).map {
                HiddenCopy(PhoneMedia(MediaKey(PRIMARY, it.toLong()), MediaKind.PHOTO), "$it")
            }
        server = setOf("0", "200")
        assertEquals(listOf(0L, 0L, 200L), runBlocking { copies.safe(many.take(1) + many) }.map { it.media.key.id })
        assertEquals(listOf(CONFIRMED_AT_ONCE, 1), asked.map { it.size })
    }
}
