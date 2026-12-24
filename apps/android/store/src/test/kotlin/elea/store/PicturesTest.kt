package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.core.Area
import elea.core.PhotoEdit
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
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

/** The pictures of edited photos: the server's, and those the phone draws until there is one. */
class PicturesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()
    private val asked = CopyOnWriteArrayList<String>()

    @Volatile
    private var assets = listOf(photo())

    /** How often the server still says that it is making a picture. */
    @Volatile
    private var making = 0

    /** What the server says instead of giving a picture. */
    @Volatile
    private var refuses: String? = null

    /** Whether the server can be reached, but for the first sync. */
    @Volatile
    private var online = true

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val path = request.url.encodedPath
                    return when {
                        path == "/api/sync" -> {
                            MockResponse.Builder().body(page(listOf(*assets.toTypedArray()), listOf(library()))).build()
                        }

                        path.startsWith("/api/assets/") && online -> {
                            val what =
                                path.substringAfterLast("/") +
                                    request.url.query
                                        ?.let { "?$it" }
                                        .orEmpty()
                            asked += what
                            refuses?.let { return refusal(it) }
                            if (making > 0) {
                                making -= 1
                                return refusal("not_ready")
                            }
                            MockResponse
                                .Builder()
                                .body(what)
                                .addHeader("Content-Type", "image/jpeg")
                                .build()
                        }

                        else -> {
                            MockResponse.Builder().code(503).build()
                        }
                    }
                }
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun refusal(code: String) =
        MockResponse
            .Builder()
            .code(404)
            .body("""{"error":"$code","message":""}""")
            .build()

    private fun photo(edit: String? = null) =
        asset(
            1,
            size = 400 to 300,
            edit = edit,
            resources =
                listOfNotNull(
                    resource(0x1001, pixels = 400 to 300),
                    edit?.let { resource(0x900, "fullSizePhoto", pixels = 400 to 300) },
                ),
        )

    private fun test(block: suspend (Library, Long) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, cache, ME, api, WritingPainter).use { library ->
                withTimeout(20.seconds) {
                    library.refresh()
                    block(library, library.timeline(TimelineView.LIBRARY).first().key(0))
                }
            }
        }

    private fun File?.text() = this?.readText()

    @Test
    fun `turning needs no more than the picture that is there`() =
        test { library, key ->
            library.image(key, Rendition.THUMBNAIL)
            online = false
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals(
                "thumbnail by 1 within 1.0 at 512",
                library.image(key, Rendition.THUMBNAIL, fetch = false).text(),
            )
            assertNull("which is all there is", library.image(key, Rendition.PREVIEW, fetch = false))
        }

    @Test
    fun `a cut picture is drawn from the preview at every size, once`() =
        test { library, key ->
            library.edit(EditChange.Set(PhotoEdit(crop = Area(0.0, 0.0, 0.5, 0.5)), "{}"), longArrayOf(key))
            val thumbnail = library.image(key, Rendition.THUMBNAIL)
            assertEquals("preview by 0 within 0.5 at 512", thumbnail.text())
            assertEquals("preview by 0 within 0.5 at 2048", library.image(key, Rendition.PREVIEW).text())
            assertEquals(thumbnail, library.image(key, Rendition.THUMBNAIL))
            assertEquals(listOf("preview"), asked.toList())
            assertNull("only the server draws all of it", library.image(key, Rendition.ORIGINAL))
        }

    @Test
    fun `the picture of an edit is turned, and another edit starts from the file`() {
        val half = settings(crop = """{"left":0.0,"top":0.0,"width":0.5,"height":1.0}""")
        assets = listOf(photo(edit(rendering = 0x900, settings = half)))
        test { library, key ->
            assertEquals("preview", library.image(key, Rendition.PREVIEW).text())
            assertEquals("preview?unedited=true", library.unedited(key, Rendition.PREVIEW).text())
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals("preview by 1 within 1.0 at 2048", library.image(key, Rendition.PREVIEW).text())
            library.edit(EditChange.Reset, longArrayOf(key))
            assertEquals("preview?unedited=true by 0 within 1.0 at 2048", library.image(key, Rendition.PREVIEW).text())
            assertEquals("both are kept", listOf("preview", "preview?unedited=true"), asked.toList())
        }
    }

    @Test
    fun `light and colour are given to the untouched photo`() {
        assets = listOf(photo(edit("pending", settings = settings(more = ""","adjustments":{"exposure":0.5}"""))))
        test { library, key ->
            assertEquals(
                "thumbnail by 0 within 1.0 at 512 in {\"exposure\":0.5}",
                library.image(key, Rendition.THUMBNAIL).text(),
            )
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals(
                "preview by 1 within 1.0 at 2048 in {\"exposure\":0.5}",
                library.image(key, Rendition.PREVIEW).text(),
            )
        }
    }

    @Test
    fun `without its photo an edit cannot be drawn until the server is back`() =
        test { library, key ->
            online = false
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertNull(library.image(key, Rendition.PREVIEW, fetch = false))
            assertThrows(ApiException::class.java) { runBlocking { library.image(key, Rendition.PREVIEW) } }
            online = true
            assertEquals("preview by 1 within 1.0 at 2048", library.image(key, Rendition.PREVIEW).text())
        }

    private suspend fun Library.original(key: Long) = original(key, Rendition.PREVIEW).text()

    @Test
    fun `the original of an edit made here is the photo without it, be the edit sent or not`() {
        assets = listOf(photo(edit(rendering = 0x900)))
        test { library, key ->
            assertEquals("preview?unedited=true", library.original(key))
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals("preview?unedited=true", library.original(key))
            library.edit(EditChange.Reset, longArrayOf(key))
            assertNull("it shows as that now", library.original(key))
            assertEquals("once", listOf("preview?unedited=true"), asked.toList())
        }
    }

    @Test
    fun `an edit on its way has an original too, and a photo without one has none`() =
        test { library, key ->
            assertNull(library.original(key))
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals("preview", library.original(key))
        }

    @Test
    fun `the untouched photo of another program's edit is waited for while the server makes it`() {
        assets = listOf(asset(1, resources = listOf(resource(0x1001), resource(0x1002, "fullSizePhoto"))))
        making = 2
        test { library, key ->
            assertNull("only what is there", library.original(key, Rendition.PREVIEW, fetch = false))
            assertEquals("preview", library.original(key))
            assertEquals("preview", library.original(key, Rendition.PREVIEW, fetch = false).text())
            assertEquals("the file itself", "original", library.original(key, Rendition.ORIGINAL).text())
            assertEquals(listOf("preview", "preview", "preview", "original"), asked.toList())
        }
    }

    @Test
    fun `looks are fitted by the thumbnail of the untouched photo, for which nobody waits`() {
        assets += photo(edit(rendering = 0x900, settings = settings(quarterTurns = 1)))
        making = 1
        test { library, key ->
            assertNull(library.thumbnailOfFile(key, fetch = false))
            val refusal =
                assertThrows(ApiException.Refused::class.java) {
                    runBlocking { library.thumbnailOfFile(key, fetch = true) }
                }
            assertEquals("not_ready", refusal.code)
            val file = library.thumbnailOfFile(key, fetch = true)
            online = false
            assertEquals(file, library.thumbnailOfFile(key, fetch = false))
            assertEquals(library.unedited(key, Rendition.THUMBNAIL, fetch = false), file)
            assertNull(library.thumbnailOfFile(4711, fetch = true))
        }
    }

    @Test
    fun `an original that is gone or cannot be had now is not waited for`() {
        assets = listOf(asset(1, resources = listOf(resource(0x1001), resource(0x1002, "fullSizePhoto"))))
        refuses = "resource_not_found"
        test { library, key ->
            assertNull(library.original(key))
            assertEquals(1, asked.size)
            online = false
            assertThrows(ApiException::class.java) { runBlocking { library.original(key) } }
        }
    }
}
