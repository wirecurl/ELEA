package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.core.Area
import elea.core.Perspective
import elea.core.PhotoEdit
import elea.core.PhotoSize
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.math.abs
import kotlin.time.Duration.Companion.seconds

private val Landscape = PhotoSize(400, 300)

class PhotoTextTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()

    @Volatile
    private var sync: String = page()

    @Volatile
    private var answer: () -> MockResponse = { answer("""{"lines":[]}""") }

    /** What the server was asked about texts, without its address. */
    private val asked = CopyOnWriteArrayList<String>()

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val path = request.url.encodedPath
                    if (path == "/api/sync") return answer(sync)
                    if (!path.endsWith("/text") && !path.endsWith("/codes")) return refusal(404, "not_found")
                    asked += path.removePrefix("/api/assets/") +
                        request.url.query
                            ?.let { "?$it" }
                            .orEmpty()
                    return answer()
                }
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun answer(body: String) = MockResponse.Builder().body(body).build()

    private fun refusal(
        status: Int,
        code: String,
    ) = MockResponse
        .Builder()
        .code(status)
        .body("""{"error":"$code","message":""}""")
        .build()

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, cache, ME, api, WritingPainter).use { withTimeout(20.seconds) { block(it) } }
        }

    private suspend fun Library.with(edit: String? = null): Long {
        val rendered = edit?.contains("geometryId") == true
        val file = resource(0x1001, pixels = 400 to 300)
        val files = listOfNotNull(file, resource(0x900, "fullSizePhoto").takeIf { rendered })
        val size = if (rendered) 300 to 400 else 400 to 300
        val photo = asset(1, size = size, resources = files, edit = edit)
        sync = page(libraries = listOf(library()), assets = listOf(photo))
        refresh()
        return timeline(TimelineView.LIBRARY).first().key(0)
    }

    private fun line(
        words: String,
        left: Double = 0.1,
        top: Double = 0.1,
        goesOn: Boolean = false,
    ): TextLine {
        val texts = words.split(' ')
        val (right, bottom) = left + 0.4 to top + 0.1
        return TextLine(
            listOf(Spot(left, top), Spot(right, top), Spot(right, bottom), Spot(left, bottom)),
            texts.mapIndexed { at, text ->
                TextWord(text, at.toDouble() / texts.size, (at + 0.9) / texts.size)
            },
            goesOn,
        )
    }

    private val read =
        """
        {"lines":[{"corners":[{"x":0.1,"y":0.1},{"x":0.5,"y":0.1},{"x":0.5,"y":0.2},{"x":0.1,"y":0.2}],"goesOn":false,
         "more":1,"words":[{"text":"LATTE","start":0,"end":0.45,"found":false},
         {"text":"2,19","start":0.5,"end":0.95,"found":true}]}]}
        """

    private fun List<TextLine>.texts() = map { line -> line.words.joinToString(" ") { it.text } }

    private fun assertBegins(
        x: Double,
        y: Double,
        lines: List<TextLine>,
    ) = lines.first().corners.first().let {
        assertTrue("$it", abs(it.x - x) < 0.002 && abs(it.y - y) < 0.002)
    }

    @Test
    fun `text comes as the server has it, with what was looked for`() =
        test { library ->
            val key = library.with()
            answer = { answer(read) }

            val lines = library.text(key, find = "2,19 & mehr")

            assertEquals(listOf("LATTE 2,19"), lines.texts())
            assertEquals(listOf(false, true), lines.single().words.map { it.found })
            library.text(key)
            library.text(key, original = true)
            val path = "${id(1)}/text"
            assertEquals(listOf("$path?find=2,19 & mehr", path, "$path?original=true"), asked)
        }

    @Test
    fun `there is none in a photo the server does not know, nor from an older server`() =
        test { library ->
            val key = library.with()
            answer = { refusal(404, "asset_not_found") }
            assertEquals(emptyList<TextLine>(), library.text(key))
            answer = { refusal(404, "not_found") }
            assertEquals(emptyList<TextLine>(), library.text(key))

            asked.clear()
            assertEquals("only on the phone, or gone", emptyList<TextLine>(), library.text(key + 1))
            assertEquals("in an album of others", emptyList<TextLine>(), library.text(ALBUM_KEYS + 1))
            assertEquals(emptyList<String>(), asked)
        }

    @Test
    fun `says why it could not be asked`() =
        test { library ->
            val key = library.with()
            answer = { answer("<html>Sign in to the hotel</html>") }
            assertThrows(ApiException.Unexpected::class.java) { runBlocking { library.text(key) } }
            answer = { refusal(500, "internal") }
            assertThrows(ApiException.Refused::class.java) { runBlocking { library.text(key) } }
            server.close()
            assertThrows(ApiException.Unreachable::class.java) { runBlocking { library.text(key) } }
        }

    @Test
    fun `an edit the server has drawn needs nothing of the phone`() =
        test { library ->
            val key = library.with(edit(rendering = 0x900))
            answer = { answer(read) }
            assertBegins(0.1, 0.1, library.text(key))
            assertEquals(listOf("${id(1)}/text"), asked)
        }

    @Test
    fun `an edit the server has yet to draw moves the text of the untouched photo`() =
        test { library ->
            val key = library.with(edit(state = "pending"))
            answer = { answer(read) }
            assertBegins(0.9, 0.1, library.text(key))
            assertBegins(0.1, 0.1, library.text(key, original = true))
            assertEquals(List(2) { "${id(1)}/text?original=true" }, asked)
        }

    @Test
    fun `an edit made here goes for the whole of it, also on top of one the server has drawn`() =
        test { library ->
            val key = library.with(edit(rendering = 0x900))
            answer = { answer(read) }
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertBegins(0.9, 0.9, library.text(key))

            library.edit(EditChange.Reset, longArrayOf(key))
            assertBegins(0.1, 0.1, library.text(key))

            val half = PhotoEdit(crop = Area(0.3, 0.0, 0.7, 1.0))
            library.edit(EditChange.Set(half, "{}"), longArrayOf(key))
            assertEquals(listOf("2,19"), library.text(key).texts())
            assertEquals(setOf("${id(1)}/text?original=true"), asked.toSet())
        }

    @Test
    fun `an edit of a newer app shows no text until the server has drawn it`() =
        test { library ->
            val key =
                library.with(edit(rendering = 0x900, settings = settings(quarterTurns = 1, more = ""","glow":2""")))
            answer = { answer(read) }
            assertBegins(0.1, 0.1, library.text(key))
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals(emptyList<TextLine>(), library.text(key))
        }

    @Test
    fun `corners go where the edit takes them`() {
        fun shown(edit: PhotoEdit) = listOf(line("LATTE")).shownIn(edit, Landscape)
        assertBegins(0.9, 0.1, shown(PhotoEdit(mirrored = true)))
        assertBegins(0.9, 0.9, shown(PhotoEdit(quarterTurns = 2)))
        assertBegins(0.1, 0.9, shown(PhotoEdit(quarterTurns = 3)))

        val slanted = shown(PhotoEdit(straighten = 10.0)).single().corners
        val across = (slanted[1].x - slanted[0].x) * 400
        val down = (slanted[1].y - slanted[0].y) * 300
        assertEquals("as long as before", 160.0, Math.hypot(across, down), 0.01)
        assertEquals(10.0, Math.toDegrees(Math.atan2(down, across)), 0.01)
    }

    @Test
    fun `a row whose beginning a crop takes away begins with what is left of it`() {
        val lines =
            listOf(
                line("Milch", left = 0.05),
                line("1,09 B", left = 0.55, goesOn = true),
                line("Summe", left = 0.05, top = 0.5),
                line("weg", left = 0.05, top = 0.7, goesOn = true),
                line("1,09", left = 0.55, top = 0.7, goesOn = true),
                line("EUR", left = 0.55, top = 0.7, goesOn = true),
            )
        val shown = lines.shownIn(PhotoEdit(crop = Area(0.5, 0.0, 0.5, 1.0)), Landscape)
        assertEquals(
            listOf("1,09 B" to false, "1,09" to false, "EUR" to true),
            shown.texts().zip(shown.map { it.goesOn }),
        )
        val untouched = lines.shownIn(PhotoEdit.NONE, Landscape)
        assertEquals(lines.map { it.words to it.goesOn }, untouched.map { it.words to it.goesOn })
    }

    @Test
    fun `in perspective the words of a line stay on what they say`() {
        val edit = PhotoEdit(perspective = Perspective(horizontal = 80.0))
        val line = line("a b c d", left = 0.4, top = 0.4)
        val shown = listOf(line).shownIn(edit, Landscape).single()
        for ((word, was) in shown.words.zip(line.words)) {
            val at = edit.placeOf(Area(0.4 + 0.4 * was.start, 0.45, 0.0, 0.0), Landscape)
            val (start, end, below, first) = shown.corners
            val left = (start.x + first.x) / 2
            assertEquals(word.text, at.left, left + ((end.x + below.x) / 2 - left) * word.start, 0.002)
        }
        val widths = shown.words.map { it.end - it.start }
        assertTrue("what is nearer takes more: $widths", widths.zipWithNext().all { (left, right) -> left > right })
    }

    private val codes =
        """
        {"codes":[{"text":"https://example.org","corners":[{"x":0.1,"y":0.1},{"x":0.3,"y":0.1},{"x":0.3,"y":0.4},
         {"x":0.1,"y":0.4}]}]}
        """

    @Test
    fun `codes come as text does, where the photo shows them`() =
        test { library ->
            val key = library.with(edit(state = "pending"))
            answer = { answer(codes) }
            val code = library.codes(key).single()
            assertEquals("https://example.org", code.text)
            code.corners.first().let { assertTrue("$it", abs(it.x - 0.9) < 0.002 && abs(it.y - 0.1) < 0.002) }
            assertEquals(
                Spot(0.1, 0.1),
                library
                    .codes(key, original = true)
                    .single()
                    .corners
                    .first(),
            )
            assertEquals(List(2) { "${id(1)}/codes?original=true" }, asked)

            library.edit(EditChange.Set(PhotoEdit(crop = Area(0.5, 0.0, 0.5, 1.0)), "{}"), longArrayOf(key))
            assertEquals("cut off", emptyList<PhotoCode>(), library.codes(key))
        }

    @Test
    fun `a server from before knows no codes, and one that fails says so`() =
        test { library ->
            val key = library.with()
            answer = { refusal(404, "not_found") }
            assertEquals(emptyList<PhotoCode>(), library.codes(key))
            assertEquals("only on the phone", emptyList<PhotoCode>(), library.codes(key + 1))
            answer = { refusal(503, "unavailable") }
            assertThrows(ApiException.Refused::class.java) { runBlocking { library.codes(key) } }
        }

    @Test
    fun `a line without its corners is left out`() {
        val broken = line("LATTE").let { it.copy(corners = it.corners.take(2)) }
        assertEquals(emptyList<TextLine>(), listOf(broken).shownIn(PhotoEdit.NONE, Landscape))
    }
}
