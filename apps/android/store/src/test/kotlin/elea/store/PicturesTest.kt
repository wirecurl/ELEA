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
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

private const val LIGHT = """{"state":"ready","process":1,"rendering":{"gain":[1.5,1.0]}}"""
private const val LIT = """{"adjustments":{"exposure":0.5}}"""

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

    /** Whether the server knows of no colours beyond sRGB in the photo. */
    @Volatile
    private var isNarrow = false

    /** Whether the server can be reached, but for the first sync. */
    @Volatile
    private var online = true

    /** What the server says of the light behind the photo. */
    @Volatile
    private var light = LIGHT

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
                            // Files are had by their own id alone.
                            if (what == "original" && "/resources/" !in path) return refusal("not_found")
                            refuses?.let { return refusal(it) }
                            if (making > 0) {
                                making -= 1
                                return refusal("not_ready")
                            }
                            if (what == "sensor-light") {
                                return MockResponse.Builder().body(light).build()
                            }
                            if (isNarrow && path.endsWith("/unedited/preview")) {
                                return MockResponse.Builder().code(204).build()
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

    /** The server gives the picture of an edit another [thumbhash], as it does that of another [file]. */
    private fun photo(
        edit: String? = null,
        file: Int = 0x1001,
        rendering: Int = 0x900,
        thumbhash: String = if (edit == null) "AQID" else "BAUG",
    ) = asset(
        1,
        size = 400 to 300,
        edit = edit,
        thumbhash = thumbhash,
        resources =
            listOfNotNull(
                resource(file, pixels = 400 to 300),
                edit?.let { resource(rendering, "fullSizePhoto", pixels = 400 to 300) },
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
                "thumbnail?unedited=true by 1 within 1.0 at 512",
                library.image(key, Rendition.THUMBNAIL, fetch = false).text(),
            )
            assertNull("which is all there is", library.image(key, Rendition.PREVIEW, fetch = false))
        }

    @Test
    fun `a cut picture is drawn from the preview at every size, once`() =
        test { library, key ->
            library.edit(EditChange.Set(PhotoEdit(crop = Area(0.0, 0.0, 0.5, 0.5)), "{}"), longArrayOf(key))
            val thumbnail = library.image(key, Rendition.THUMBNAIL)
            assertEquals("preview?unedited=true by 0 within 0.5 at 512", thumbnail.text())
            assertEquals("preview?unedited=true by 0 within 0.5 at 2048", library.image(key, Rendition.PREVIEW).text())
            assertEquals(thumbnail, library.image(key, Rendition.THUMBNAIL))
            assertEquals(listOf("preview?unedited=true"), asked.toList())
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
                "thumbnail?unedited=true by 0 within 1.0 at 512 in {\"exposure\":0.5} for 400 pixels",
                library.image(key, Rendition.THUMBNAIL).text(),
            )
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals(
                "preview?unedited=true by 1 within 1.0 at 2048 in {\"exposure\":0.5} for 400 pixels",
                library.image(key, Rendition.PREVIEW).text(),
            )
        }
    }

    @Test
    fun `spots and eyes are drawn on the untouched photo`() {
        val spot = """{"radius":0.01,"pieces":[{"points":[[0.4,0.3]],"from":[0.05,0.0]}]}"""
        val eye = """{"at":[0.4,0.3],"radius":0.01,"least":1.5}"""
        assets = listOf(photo(edit("pending", settings = settings(more = ""","retouch":[$spot],"eyes":[$eye]"""))))
        test { library, key ->
            assertEquals(
                "preview?unedited=true by 0 within 1.0 at 2048 without 1 spots and 1 red eyes",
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
            assertEquals("preview?unedited=true by 1 within 1.0 at 2048", library.image(key, Rendition.PREVIEW).text())
        }

    /** How all of a photo is asked for whose picture has this thumbhash. */
    private suspend fun Library.asksFor(
        key: Long,
        vararg thumbhash: Byte = byteArrayOf(1, 2, 3),
    ) = "v=${checkNotNull(asset(key).first()).file.id}.${versionOf(thumbhash).toHexString()}"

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
    fun `the file of an edited photo is had as it arrived`() {
        assets = listOf(photo(edit(rendering = 0x900)))
        test { library, key ->
            assertEquals("original", library.unedited(key, Rendition.ORIGINAL).text())
        }
    }

    @Test
    fun `an edit on its way has an original too, and a photo without one has none`() =
        test { library, key ->
            assertNull(library.original(key))
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals("preview?unedited=true", library.original(key))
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
    fun `a photo is had in full size once the server has made it, and stays, also once it is edited`() {
        making = 2
        test { library, key ->
            val full = "unedited?${library.asksFor(key)}"
            assertNull("only what is there", library.fullSize(key, fetch = false))
            assertEquals(full, library.fullSize(key).text())
            library.edit(EditChange.Turn(1), longArrayOf(key))
            assertEquals(full, library.fullSize(key).text())
            assets = listOf(photo(edit(rendering = 0x900)))
            library.refresh()
            online = false
            assertEquals(full, library.fullSize(key).text())
            assertEquals("once it was made", 3, asked.size)
            assertNull("no such photo", library.fullSize(4711))
        }
    }

    @Test
    fun `a photo that the server develops anew is had anew in full size and in all colours`() =
        test { library, key ->
            library.fullSize(key)
            library.wide(key)
            assets = listOf(photo(thumbhash = "BwgJ"))
            library.refresh()
            assertNull(library.fullSize(key, fetch = false))
            assertNull(library.wide(key, fetch = false))
            val anew = library.asksFor(key, 7, 8, 9)
            assertEquals("unedited?$anew", library.fullSize(key).text())
            assertEquals("preview?$anew", library.wide(key).text())
        }

    @Test
    fun `an edited photo that was never seen without its edit is had in full size`() {
        assets = listOf(photo(edit(rendering = 0x900)))
        test { library, key ->
            val file = checkNotNull(library.asset(key).first()).file.id
            assertEquals("unedited?v=$file.00000000", library.fullSize(key).text())
            online = false
            assertEquals("unedited?v=$file.00000000", library.fullSize(key).text())
        }
    }

    @Test
    fun `without the server there is no photo in full size, and none that it cannot make`() {
        test { library, key ->
            online = false
            assertThrows(ApiException::class.java) { runBlocking { library.fullSize(key) } }
            online = true
            refuses = "rendition_unavailable"
            assertNull(library.fullSize(key))
        }
    }

    @Test
    fun `an editor gets the preview in all colours once the server has made it, and it stays`() {
        making = 2
        test { library, key ->
            val wide = "preview?${library.asksFor(key)}"
            assertNull("only what is there", library.wide(key, fetch = false))
            assertEquals(wide, library.wide(key).text())
            online = false
            assertEquals(wide, library.wide(key).text())
            assertEquals("once it was made", 3, asked.size)
            assertNull("no such photo", library.wide(4711))
            assertNull("the other one is another", library.unedited(key, Rendition.PREVIEW, fetch = false))
        }
    }

    @Test
    fun `a photo in sRGB has no other preview, which is asked once`() {
        isNarrow = true
        test { library, key ->
            assertNull(library.wide(key))
            assertNull(library.wide(key))
            assertEquals(1, asked.size)
            library.edit(EditChange.Set(PhotoEdit(), LIT), longArrayOf(key))
            assertEquals(
                "preview?unedited=true by 0 within 1.0 at 2048 in {\"exposure\":0.5} for 400 pixels",
                library.image(key, Rendition.PREVIEW).text(),
            )
        }
    }

    @Test
    fun `an older server and one out of reach have no other preview`() {
        test { library, key ->
            refuses = "not_found"
            assertNull(library.wide(key))
            assertEquals("nor is it asked again and again", 1, asked.size)
            refuses = null
            online = false
            assertThrows(ApiException::class.java) { runBlocking { library.wide(key) } }
        }
    }

    @Test
    fun `an editor gets the light behind a photo once the server has made it, and it stays on the phone`() {
        making = 2
        test { library, key ->
            assertNull("only what is there", library.sensorLight(key, fetch = false))
            val found = library.sensorLight(key) as SensorLight.Found
            assertEquals("picture?${library.asksFor(key)}", found.picture.text())
            assertEquals("""{"gain":[1.5,1.0]}""", found.rendering)
            assertEquals("once it was made", List(3) { "sensor-light" } + found.picture.text(), asked.toList())
            asked.clear()
            assertEquals(found.picture, (library.sensorLight(key) as SensorLight.Found).picture)
            assertEquals("the picture is had once", listOf("sensor-light"), asked.toList())
            online = false
            val kept = library.sensorLight(key, fetch = false) as SensorLight.Found
            assertEquals(found.picture to found.rendering, kept.picture to kept.rendering)
            assertThrows(ApiException::class.java) { runBlocking { library.sensorLight(key) } }
            assertNull("no such photo", library.sensorLight(4711))
        }
    }

    @Test
    fun `light that the server developed anew is had anew, and refused light goes`() =
        test { library, key ->
            library.sensorLight(key)
            light = LIGHT.replace("1.5", "1.75")
            asked.clear()
            assertEquals("""{"gain":[1.75,1.0]}""", (library.sensorLight(key) as SensorLight.Found).rendering)
            assertEquals("not beside the old picture", 2, asked.size)
            light = """{"state":"refused","reason":"unlike"}"""
            assertEquals(SensorLight.Refused, library.sensorLight(key))
            assertNull(library.sensorLight(key, fetch = false))
        }

    @Test
    fun `an edit from the light behind a photo is drawn from it once it is there`() =
        test { library, key ->
            library.sensorLight(key)
            val light = "picture?${library.asksFor(key)}"
            library.edit(EditChange.Set(PhotoEdit(), LIT), longArrayOf(key))
            val drawn = checkNotNull(library.image(key, Rendition.THUMBNAIL).text())
            assertFalse("not one that starts from the picture: $drawn", light in drawn)
            library.edit(EditChange.Set(PhotoEdit(), LIT.dropLast(1) + ",$RAW}"), longArrayOf(key))
            val lit = library.image(key, Rendition.THUMBNAIL).text()
            assertEquals(drawn.replace(" for ", " from $light for "), lit)
        }

    @Test
    fun `light in a way of a later server and a photo without a RAW have none`() =
        test { library, key ->
            for (later in listOf(LIGHT.replace(":1,", ":2,"), """{"state":"later"}""", """{"state":"ready"}""")) {
                light = later
                assertNull(later, library.sensorLight(key))
            }
            assertEquals("no picture is loaded in vain", List(3) { "sensor-light" }, asked.toList())
            refuses = "raw_not_found"
            assertNull(library.sensorLight(key))
        }

    @Test
    fun `the light behind another file of the photo is another`() =
        test { library, key ->
            library.sensorLight(key)
            assets = listOf(photo(file = 0x1005))
            library.refresh()
            assertNull(library.sensorLight(key, fetch = false))
        }

    @Test
    fun `light is drawn from all colours that are there, and all else from the other preview`() =
        test { library, key ->
            val wide = "preview?${library.asksFor(key)}"
            library.wide(key)
            library.unedited(key, Rendition.PREVIEW)
            online = false
            library.edit(EditChange.Set(PhotoEdit(), LIT), longArrayOf(key))
            for ((rendition, side) in listOf(Rendition.THUMBNAIL to 512, Rendition.PREVIEW to 2048)) {
                assertEquals(
                    "$wide by 0 within 1.0 at $side in {\"exposure\":0.5} for 400 pixels",
                    library.image(key, rendition).text(),
                )
            }
            library.edit(EditChange.Set(PhotoEdit(quarterTurns = 1), "{}"), longArrayOf(key))
            assertEquals("preview?unedited=true by 1 within 1.0 at 2048", library.image(key, Rendition.PREVIEW).text())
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
    fun `what was loaded of a photo is still there for a look once the server has drawn an edit of it`() =
        test { library, key ->
            val (thumbnail, preview) =
                listOf(Rendition.THUMBNAIL, Rendition.PREVIEW).map { checkNotNull(library.image(key, it)) }
            assertEquals(
                "not a newer edit's",
                listOf("thumbnail?unedited=true", "preview?unedited=true"),
                asked.toList(),
            )

            for ((rendering, thumbhash) in listOf(0x900 to "BAUG", 0x901 to "BwgJ")) {
                assets = listOf(photo(edit(rendering = rendering), rendering = rendering, thumbhash = thumbhash))
                library.refresh()
                online = false
                assertEquals(thumbnail, library.thumbnailOfFile(key, fetch = false))
                assertEquals(preview, library.unedited(key, Rendition.PREVIEW, fetch = false))
                assertEquals(preview, library.original(key, Rendition.PREVIEW, fetch = false))
                assertNull("the edit was never loaded", library.image(key, Rendition.THUMBNAIL, fetch = false))
                online = true
            }

            assets = listOf(photo())
            library.refresh()
            assertEquals("nor is it lost without the edit", thumbnail, library.image(key, Rendition.THUMBNAIL))
            assertEquals(2, asked.size)
        }

    @Test
    fun `what is loaded without the edit is no second picture of the photo`() =
        test { library, key ->
            assets = listOf(photo(edit(rendering = 0x900)))
            library.refresh()
            val file = library.thumbnailOfFile(key, fetch = true)
            assets = listOf(photo())
            library.refresh()
            online = false
            assertEquals(file, library.image(key, Rendition.THUMBNAIL))
        }

    @Test
    fun `the picture of a photo is not that of another file it is made from now`() =
        test { library, key ->
            library.image(key, Rendition.THUMBNAIL)
            assets = listOf(photo(edit(rendering = 0x900)))
            library.refresh()
            assets = listOf(photo(edit(rendering = 0x901), file = 0x1005, rendering = 0x901))
            library.refresh()
            assertNull(library.thumbnailOfFile(key, fetch = false))
            assertEquals("thumbnail?unedited=true", library.thumbnailOfFile(key, fetch = true).text())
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
