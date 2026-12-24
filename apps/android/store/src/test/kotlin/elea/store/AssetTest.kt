package elea.store

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AssetTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
    }

    @After
    fun close() = database.close()

    private fun stored(
        asset: String,
        libraries: List<String> = listOf(library()),
    ): Asset? {
        Mirror(database).apply(parsed(page(listOf(asset), libraries, listOf(user()))), sync = 1)
        val key = database.look { it.query("SELECT key FROM assets") { row -> row.getLong(0) } }.single()
        return database.look { readAsset(it, key) }
    }

    private fun shown(
        display: String,
        kind: String,
        vararg files: String,
    ) = stored(asset(0x1, kind = kind, display = display, resources = files.asList()))?.shown?.id

    @Test
    fun `tells when, where and by whom`() {
        val asset = checkNotNull(stored(asset(1, city = "Köln", size = 40 to 30)))

        assertEquals(CaptureSource.OFFSET to 7200, asset.source to asset.offsetSeconds)
        assertEquals(Place("Köln", null, "DE"), asset.place)
        assertEquals("Anna", asset.contributor)
        assertEquals(40 to 30, asset.width to asset.height)
        assertEquals(false, asset.isShared)
    }

    @Test
    fun `tells the user's own from what someone else added`() {
        assertEquals(true, stored(asset(1))?.isOwn)
        assertEquals(false, stored(asset(1, contributor = BEN))?.isOwn)
    }

    @Test
    fun `without a time it says so`() {
        val asset = checkNotNull(stored(asset(1, taken = null)))

        assertNull(asset.source)
        assertNull(asset.offsetSeconds)
    }

    @Test
    fun `an asset of the shared library is, also before its library has arrived`() {
        assertEquals(true, stored(asset(1, library = SHARED), listOf(library(SHARED, "shared")))?.isShared)
        val early = checkNotNull(stored(asset(1, library = PERSONAL), emptyList()))
        assertNull(early.libraryName)
        assertEquals(false, early.isShared)
    }

    @Test
    fun `shows an edit before the original`() {
        assertEquals(id(2), shown("processed", "image", resource(1), resource(2, "fullSizePhoto")))
        assertEquals(id(1), shown("processed", "video", resource(1, "video"), resource(2, "fullSizePhoto")))
    }

    @Test
    fun `shows the server's picture of an edit it knows nothing of`() {
        val edit =
            """
            "edit":{"settings":{"mirrored":false,"quarterTurns":1,"straighten":0,
             "crop":{"left":0,"top":0,"width":1,"height":1},"tone":{"exposure":1}},"state":"ready",
             "rendering":{"id":"${id(2)}","width":3,"height":4,"size":10}},
            """
        val files = listOf(resource(1), resource(2, "fullSizePhoto"))
        val asset = checkNotNull(stored(asset(1, size = 3 to 4, resources = files).replaceFirst("{", "{$edit")))

        assertEquals(id(2), asset.shown.id)
        assertEquals(3 to 4, asset.width to asset.height)
    }

    @Test
    fun `shows a RAW only when asked to`() {
        val files = arrayOf(resource(1), resource(2, "alternatePhoto", raw = true), resource(3, "fullSizePhoto"))

        assertEquals(id(3), shown("processed", "image", *files))
        assertEquals(id(2), shown("raw", "image", *files))
    }

    @Test
    fun `is a RAW pair with a RAW the server can show and a photo next to it`() {
        val raw = resource(2, "alternatePhoto", raw = true, mimeType = "image/x-adobe-dng")

        fun isPair(vararg files: String) = stored(asset(1, resources = files.asList()))?.isRawPair
        assertEquals(true, isPair(resource(1), raw))
        assertEquals("the RAW came first", true, isPair(resource(1, "fullSizePhoto"), resource(3, raw = true)))
        assertEquals(
            "one it cannot read",
            false,
            isPair(resource(1), resource(2, "alternatePhoto", raw = true, mimeType = null)),
        )
        assertEquals(false, isPair(raw))
        assertEquals(false, isPair(resource(1), resource(3, "fullSizePhoto")))
        assertEquals("an edit's own", false, isPair(resource(1), resource(3, "adjustmentBasePhoto", raw = true)))
    }

    @Test
    fun `of two alike it shows the newer, and without any it knows the primary`() {
        assertEquals(id(2), shown("processed", "image", resource(1), resource(2)))
        assertEquals(id(0x1001), shown("processed", "image", resource(0x1001, "photoProxy"), resource(0x1002, "audio")))
    }

    @Test
    fun `a file of a kind that only a newer app knows is told of without one`() {
        val asset =
            checkNotNull(stored(asset(1, resources = listOf(resource(1), resource(2, "hologram", name = "a.x")))))

        assertEquals(listOf(Role.PHOTO, null), asset.resources.map { it.role })
        assertEquals("a.x", asset.resources[1].name)
    }

    private fun original(vararg files: String) = stored(asset(1, resources = files.asList()))?.original?.id

    @Test
    fun `an edit that came with the photo has the untouched one beside it`() {
        assertEquals(id(1), original(resource(1), resource(2, "fullSizePhoto")))
        assertEquals("whatever came first", id(2), original(resource(1, "fullSizePhoto"), resource(2)))
        assertEquals("not its RAW", id(2), original(resource(1, raw = true), resource(2), resource(3, "fullSizePhoto")))
        assertEquals("its RAW alone", id(1), original(resource(1, raw = true), resource(3, "fullSizePhoto")))
        assertNull("nobody has it", original(resource(3, "fullSizePhoto")))
    }

    @Test
    fun `of two versions of a photo the first is the original`() {
        assertEquals(id(1), original(resource(1), resource(2)))
        assertEquals(id(1), original(resource(1), resource(2), resource(3)))
    }

    @Test
    fun `one that shows as it was taken has no other original`() {
        assertNull(original(resource(1)))
        assertNull("the still of a Live Photo", original(resource(1), resource(2, "pairedVideo")))
        assertNull("the photo of a RAW pair", original(resource(1), resource(2, "alternatePhoto", raw = true)))
    }

    @Test
    fun `a RAW is as the camera took it`() {
        val pair = listOf(resource(1), resource(2, "alternatePhoto", raw = true))
        assertNull(checkNotNull(stored(asset(1, display = "raw", resources = pair))).original)
    }

    @Test
    fun `a video has no original to show`() {
        val files = listOf(resource(1, "video"), resource(2, "fullSizeVideo"))
        assertNull(checkNotNull(stored(asset(1, kind = "video", resources = files))).original)
    }
}
