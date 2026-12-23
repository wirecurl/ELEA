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
            library.edit(EditChange.Set(PhotoEdit(crop = Area(0.0, 0.0, 0.5, 0.5))), longArrayOf(key))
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
            assertEquals("preview?unedited=true", library.unedited(key).text())
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals("preview by 1 within 1.0 at 2048", library.image(key, Rendition.PREVIEW).text())
            library.edit(EditChange.Reset, longArrayOf(key))
            assertEquals("preview?unedited=true by 0 within 1.0 at 2048", library.image(key, Rendition.PREVIEW).text())
            assertEquals("both are kept", listOf("preview", "preview?unedited=true"), asked.toList())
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
}
