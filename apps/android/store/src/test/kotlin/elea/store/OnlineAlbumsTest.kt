package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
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
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import kotlin.time.Duration.Companion.seconds

/** Albums the sync does not bring: those of others, smart ones, and what others put into those of the user. */
class OnlineAlbumsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()

    /** What was asked, as `METHOD path`, with the query of what is in albums. */
    private val asked = CopyOnWriteArrayList<String>()
    private val answers = ConcurrentHashMap<String, (RecordedRequest) -> MockResponse>()

    /** Whether the server gets changes; else they stay in the queue. */
    @Volatile
    private var takesChanges = true

    private val album = id(9)
    private val inAlbum = TimelineView.Album(album)

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val name = "${request.method} ${request.url.encodedPath}"
                    asked += name + (
                        request.url.encodedQuery
                            ?.let { "?$it" }
                            .orEmpty()
                    )
                    if (name == "POST /api/commands" && !takesChanges) return answer(503, "")
                    return answers[name]?.invoke(request) ?: answer(404, """{"error":"not_found","message":""}""")
                }
            }
        on("POST /api/commands", "{}")
        sync()
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun answer(
        status: Int,
        body: String,
        vararg headers: Pair<String, String>,
    ) = MockResponse
        .Builder()
        .code(status)
        .body(body)
        .apply { headers.forEach { (name, value) -> addHeader(name, value) } }
        .build()

    private fun on(
        name: String,
        body: String,
    ) {
        answers[name] = { answer(200, body) }
    }

    private fun sync(
        assets: List<String> = emptyList(),
        albums: List<String> = emptyList(),
        entries: List<String> = emptyList(),
        tombstones: List<String> = emptyList(),
        seq: Long? = null,
    ) = on(
        "GET /api/sync",
        page(
            assets,
            listOf(library()),
            listOf(user()),
            albums = albums,
            albumAssets = entries,
            tombstones = tombstones,
            seq = seq,
        ),
    )

    private fun albums(vararg albums: String) = on("GET /api/albums", albums.toList().toString())

    private fun entries(
        vararg items: String,
        album: Int = 9,
    ) = on("GET /api/albums/${id(album)}/assets", items(*items))

    private fun picture(
        number: Int,
        album: Int = 9,
        rendition: String = "thumbnail",
        content: String = "$rendition $number",
    ) {
        answers["GET /api/albums/${id(album)}/assets/${id(number)}/$rendition"] = {
            answer(200, content, "Content-Type" to "image/jpeg")
        }
    }

    private fun test(block: suspend CoroutineScope.(Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, cache, ME, api, WritingPainter).use { withTimeout(20.seconds) { block(it) } }
        }

    private suspend fun Library.album() = albums().first().singleOrNull { it.id == album }

    /** Reads what is in the album once, as opening it does. */
    private suspend fun Library.open(id: String = album) = reading(id).first()

    private suspend fun Library.shown(view: TimelineView = inAlbum) = timeline(view).first()

    private val Timeline.all get() = (0 until size)

    private val Timeline.keys get() = LongArray(size, ::key)

    /** Every file the phone keeps of what others show. */
    private fun files() = cache.walk().filter { it.isFile && "/shared/" in it.path }.toList()

    private suspend fun Library.key(number: Int): Long =
        timeline(TimelineView.LIBRARY).first().let { all ->
            all.keys.first { asset(it).first()?.resources?.any { file -> file.id == id(number + 0x1000) } == true }
        }

    @Test
    fun `lists what others share and what fills itself among the albums`() =
        test { library ->
            sync(albums = listOf(album(8, name = "Own", createdAt = "2024-01-01T00:00:00Z")))
            albums(
                told(9, name = "Ben's", count = 12, role = "contributor", members = 2, cover = 3),
                told(
                    10,
                    name = "Best of",
                    count = 7,
                    role = "owner",
                    members = 0,
                    smart = true,
                    criteriaGone = true,
                    createdAt = "2024-02-01T00:00:00Z",
                ),
                told(8, name = "Own", role = "owner", members = 0, createdAt = "2024-01-01T00:00:00Z"),
            )
            library.refresh()

            val (bens, smart, own) = library.albums().first()
            assertEquals(listOf("Ben's", "Best of", "Own"), listOf(bens, smart, own).map { it.name })
            assertEquals("Ben" to AlbumRole.CONTRIBUTOR, bens.owner to bens.role)
            assertEquals(Triple(12, 2, true), Triple(bens.count, bens.members, bens.takesPhotos))
            assertFalse("nobody has opened it yet", bens.isRead)
            assertNotNull(bens.cover)
            assertEquals(null to AlbumRole.OWNER, smart.owner to smart.role)
            assertTrue(smart.isSmart && smart.lacksCriteria)
            assertFalse(smart.takesPhotos)
            assertEquals(Album(id(8), "Own", 0, cover = null), own)
        }

    @Test
    fun `an album of the user's that left the server does not come back with the list`() =
        test { library ->
            albums(told(9, role = "owner", members = 0))
            library.refresh()
            assertNull("the sync that followed did not bring it", library.album())
        }

    @Test
    fun `shows what others share in one order with the user's own`() =
        test { library ->
            sync(assets = listOf(asset(1, taken = "2024-05-02T12:00:00")))
            albums(told(9, count = 4, role = "contributor"))
            entries(
                seenItem(2, taken = "2024-05-01T12:00:00"),
                ownItem(1),
                seenItem(
                    3,
                    taken = "2024-05-03T12:00:00",
                    kind = "video",
                    canDownload = true,
                    addedBy = user(id(77), "Cleo"),
                ),
                seenItem(4, taken = null),
            )
            library.refresh()
            assertNull(library.open())

            val shown = library.shown()
            assertEquals(4, shown.size)
            assertEquals(listOf(true, false, true, true), shown.all.map(shown::isOnlyInAlbum))
            assertEquals(listOf("Ben", null, "Cleo", "Ben"), shown.all.map { shown.entry(it)?.addedBy })
            assertEquals(listOf(false, true, false, false), shown.all.map { shown.entry(it)?.canRemove })
            assertEquals(listOf(false, true, true, false), shown.all.map { shown.entry(it)?.canSave })
            assertEquals(listOf(false, false, true, false), shown.all.map(shown::isVideo))
            assertEquals(0.75f, shown.ratio(0))
            assertEquals("no place is known", emptyList<CityName>(), shown.months.single().places)
            assertEquals(4 to true, library.album()?.let { it.count to it.isRead })

            val undated = checkNotNull(library.sharedPicture(shown.key(3)).first())
            assertNull(undated.takenAt)
            assertEquals("after the last with a time", shown.takenAt(2), shown.takenAt(3))
            val video = checkNotNull(library.sharedPicture(shown.key(2)).first())
            assertEquals(
                9000L to AlbumEntry("Cleo", canRemove = false, canSave = true),
                video.durationMs to video.entry,
            )
            assertNull("the libraries know nothing of it", library.asset(shown.key(2)).first())
            assertEquals(1, library.shown(TimelineView.LIBRARY).size)
        }

    @Test
    fun `reads page after page`() =
        test { library ->
            albums(told(9, count = 501))
            answers["GET /api/albums/$album/assets"] = { request ->
                if (request.url.queryParameter("offset") == "0") {
                    answer(200, items(*Array(500) { seenItem(it + 100) }, hasMore = true))
                } else {
                    answer(200, items(seenItem(600)))
                }
            }
            library.refresh()
            library.open()

            assertEquals(501, library.shown().size)
            assertEquals(
                listOf("offset=0&limit=500", "offset=500&limit=500"),
                asked.filter { it.startsWith("GET /api/albums/$album/assets") }.map { it.substringAfter('?') },
            )
        }

    @Test
    fun `gets pictures and videos through the album`() =
        test { library ->
            albums(told(9, count = 2, cover = 2))
            entries(seenItem(2), seenItem(3, kind = "video"))
            picture(2)
            picture(2, rendition = "preview")
            answers["GET /api/albums/$album/assets/${id(3)}/video"] = { answer(206, "x") }
            library.refresh()
            library.open()
            val (photo, video) = library.shown().keys.toList()

            assertEquals("thumbnail 2", library.image(photo, Rendition.THUMBNAIL)?.readText())
            assertEquals("preview 2", library.image(photo, Rendition.PREVIEW)?.readText())
            assertNull("the album gives none away", library.image(photo, Rendition.ORIGINAL))
            assertEquals("the cover is the same picture", photo, library.album()?.cover?.key)
            assertEquals(
                "/api/albums/$album/assets/${id(3)}/video",
                library.video(video, setOf(VideoCodec.H264))?.best?.encodedPath,
            )
            assertNull(library.metadata(photo))
            assertTrue(asked.none { it.startsWith("GET /api/assets") })
        }

    @Test
    fun `the list and what was opened stay without a connection`() {
        albums(told(9, name = "Ben's", count = 1, cover = 2))
        entries(seenItem(2))
        picture(2)
        test { library ->
            library.refresh()
            library.open()
            library.image(library.shown().key(0), Rendition.THUMBNAIL)
        }
        server.close()
        test { library ->
            library.refresh()
            assertEquals(Problem.OFFLINE, library.status.value.problem)
            assertTrue(library.open() is ApiException.Unreachable)
            assertEquals("Ben's" to 1, library.album()?.let { it.name to it.count })
            val picture = library.image(library.shown().key(0), Rendition.THUMBNAIL, fetch = false)
            assertEquals("thumbnail 2", picture?.readText())
        }
    }

    @Test
    fun `nothing of somebody else stays on the phone once they stop sharing`() =
        test { library ->
            sync(assets = listOf(asset(1)))
            albums(told(9, count = 3, cover = 2))
            entries(ownItem(1), seenItem(2), seenItem(3))
            picture(2)
            picture(2, rendition = "preview")
            picture(3)
            library.refresh()
            library.open()
            val keys = library.shown().keys
            keys.forEach { library.image(it, Rendition.THUMBNAIL) }
            library.image(keys.first { it >= ALBUM_KEYS }, Rendition.PREVIEW)
            assertEquals(3, files().size)

            albums()
            library.refresh()

            assertNull(library.album())
            assertEquals(0, library.shown().size)
            assertEquals(emptyList<File>(), files())
            keys.filter { it >= ALBUM_KEYS }.forEach {
                assertNull(library.sharedPicture(it).first())
                assertNull(library.image(it, Rendition.THUMBNAIL))
                assertNull(library.video(it, setOf(VideoCodec.H264)))
            }
            val left = store().use { store -> store.look { it.query("SELECT 1 FROM online_entries") { } } }
            assertEquals("not even what they were", 0, left.size)
            assertEquals("the user's own photo stays", 1, library.shown(TimelineView.LIBRARY).size)
        }

    private fun store() = Database(folder.root.walk().first { it.name == "library.sqlite" })

    @Test
    fun `an album that ends while it is open is gone at once`() =
        test { library ->
            albums(told(9, count = 1))
            entries(seenItem(2))
            picture(2)
            library.refresh()
            library.open()
            library.image(library.shown().key(0), Rendition.THUMBNAIL)

            answers["GET /api/albums/$album/assets"] = { answer(404, """{"error":"album_not_found","message":""}""") }
            library.open()

            assertNull(library.album())
            assertEquals(emptyList<File>(), files())
        }

    @Test
    fun `a photo taken out of the album goes with its files, unless another album shows it`() =
        test { library ->
            albums(told(9, count = 3, cover = 2), told(10, count = 1))
            entries(seenItem(2), seenItem(3), seenItem(4))
            entries(seenItem(4), album = 10)
            listOf(2, 3, 4).forEach { picture(it) }
            library.refresh()
            library.open()
            library.open(id(10))
            library.shown().keys.forEach { library.image(it, Rendition.THUMBNAIL) }
            assertEquals(3, files().size)

            albums(told(9, count = 0), told(10, count = 1))
            entries()
            library.refresh()
            library.open()

            assertEquals(0, library.shown().size)
            assertEquals("Photo 4 is in the other", listOf("thumbnail 4"), files().map(File::readText))
        }

    @Test
    fun `a picture that arrives after sharing ended is not kept`() =
        test { library ->
            albums(told(9, count = 1))
            entries(seenItem(2))
            library.refresh()
            library.open()
            val key = library.shown().key(0)
            val asking = CountDownLatch(1)
            val answering = CountDownLatch(1)
            answers["GET /api/albums/$album/assets/${id(2)}/thumbnail"] = {
                asking.countDown()
                answering.await()
                answer(200, "thumbnail", "Content-Type" to "image/jpeg")
            }
            val image = async(Dispatchers.IO) { library.image(key, Rendition.THUMBNAIL) }
            asking.await()
            albums()
            library.refresh()
            answering.countDown()

            assertNull(image.await())
            assertEquals(emptyList<File>(), files())
        }

    @Test
    fun `what is left of a store nobody closed in time goes with the next start`() {
        albums(told(9, count = 1))
        entries(seenItem(2))
        picture(2)
        test { library ->
            library.refresh()
            library.open()
            library.image(library.shown().key(0), Rendition.THUMBNAIL)
        }
        store().use { store -> store.write { forgetAlbum(it, album) } }
        test {
            while (files().isNotEmpty()) kotlinx.coroutines.delay(10)
        }
    }

    @Test
    fun `a contributor adds photos, which never leave while the server takes them`() =
        test { library ->
            sync(assets = listOf(asset(1, taken = "2024-05-02T12:00:00")))
            albums(told(9, count = 1, role = "contributor", cover = 2))
            entries(seenItem(2))
            library.refresh()
            library.open()
            answers["POST /api/commands"] = {
                albums(told(9, count = 2, role = "contributor", cover = 1, coverInLibrary = true))
                entries(seenItem(2), ownItem(1))
                answer(200, "{}")
            }
            val counts = Channel<Pair<Int?, Int>>(Channel.UNLIMITED)
            val following =
                launch(Dispatchers.IO) {
                    launch { library.albums().collect { all -> counts.send(all.single().count to -1) } }
                    launch { library.timeline(inAlbum).collect { counts.send(null to it.size) } }
                }
            val before = listOf(counts.receive(), counts.receive())

            val own = library.key(1)
            assertTrue(library.change(listOf(AlbumChange.Add(album, longArrayOf(own)))))
            val added = library.shown()
            assertEquals(AlbumEntry(null, canRemove = true, canSave = true), added.entry(added.indexOf(own)))
            assertEquals("added last", own, library.album()?.cover?.key)
            library.status.first { it.waiting == 0 }
            library.refresh()
            library.refresh()

            assertEquals(2, library.shown().size)
            assertEquals(2, library.album()?.count)
            following.cancel()
            val seen = before + generateSequence { counts.tryReceive().getOrNull() }
            assertTrue("$seen", seen.dropWhile { it.first != 2 && it.second != 2 }.none { it.second == 1 })
            assertEquals(listOf(1, 2), seen.mapNotNull { it.first }.distinct())
        }

    @Test
    fun `adding to an album nobody opened counts at once and once`() =
        test { library ->
            sync(assets = listOf(asset(1)))
            albums(told(9, count = 5, role = "contributor"))
            library.refresh()
            takesChanges = false
            library.change(listOf(AlbumChange.Add(album, longArrayOf(library.key(1)))))
            assertEquals(6, library.album()?.count)
        }

    @Test
    fun `an album that cannot be read counts what was added once`() =
        test { library ->
            sync(assets = listOf(asset(1)))
            albums(told(9, count = 5, role = "contributor"))
            answers["GET /api/albums/$album/assets"] = { answer(500, "") }
            library.refresh()
            library.change(listOf(AlbumChange.Add(album, longArrayOf(library.key(1)))))
            library.status.first { it.waiting == 0 }
            assertEquals("sent, but not told of", 6, library.album()?.count)

            albums(told(9, count = 6, role = "contributor"))
            repeat(2) {
                library.refresh()
                assertEquals("the list knows of it", 6, library.album()?.count)
            }
        }

    @Test
    fun `what the list knew before the server answered counts once`() =
        test { library ->
            sync(assets = listOf(asset(1)), seq = 10)
            albums(told(9, count = 5, role = "contributor", asOf = 10))
            answers["GET /api/albums/$album/assets"] = { answer(500, "") }
            library.refresh()
            takesChanges = false
            library.change(listOf(AlbumChange.Add(album, longArrayOf(library.key(1)))))
            albums(told(9, count = 6, role = "contributor", asOf = 11))
            sync(seq = 11)
            library.refresh()

            answers["GET /api/albums"] = { answer(500, "") }
            on("POST /api/commands", """{"id":"${id(1)}","appliedAt":"2026-12-01T10:00:00Z","seq":11}""")
            takesChanges = true
            library.refresh()
            library.status.first { it.waiting == 0 }
            assertEquals(6, library.album()?.count)
        }

    @Test
    fun `asks for the list once more when the sync has outrun it`() =
        test { library ->
            val lists = ArrayDeque(listOf(told(9, count = 5, asOf = 10), told(9, count = 4, asOf = 12)))
            answers["GET /api/albums"] = { answer(200, listOf(lists.removeFirst()).toString()) }
            sync(assets = listOf(asset(1)), seq = 12)
            library.refresh()
            assertEquals(4, library.album()?.count)

            // Nothing of the user's changed meanwhile, or the list was no older.
            lists += told(9, count = 5, asOf = 14)
            sync(seq = 15)
            library.refresh()
            lists += told(9, count = 6, asOf = 16)
            sync(assets = listOf(asset(1)), seq = 16)
            library.refresh()
            assertEquals(6, library.album()?.count)
            assertEquals(4, asked.count { it == "GET /api/albums" })
        }

    @Test
    fun `an older list does not take back the count of what was sent since`() =
        test { library ->
            sync(assets = listOf(asset(1)))
            albums(told(9, count = 5, role = "contributor"))
            answers["GET /api/albums/$album/assets"] = { answer(500, "") }
            library.refresh()
            val (isAsked, goesOn) = List(2) { CountDownLatch(1) }
            answers["GET /api/albums"] = {
                isAsked.countDown()
                goesOn.await()
                answer(200, listOf(told(9, count = 5, role = "contributor")).toString())
            }
            val refresh = async { library.refresh() }
            withContext(Dispatchers.IO) { isAsked.await() }
            library.change(listOf(AlbumChange.Add(album, longArrayOf(library.key(1)))))
            library.status.first { it.waiting == 0 }
            goesOn.countDown()
            refresh.await()
            assertEquals(6, library.album()?.count)

            albums(told(9, count = 9, role = "contributor"))
            library.refresh()
            assertEquals("the next one counts", 9, library.album()?.count)
        }

    @Test
    fun `what the user adds to a shared album of their own counts before and after the sync brings it`() =
        test { library ->
            fun brings(vararg entries: String) =
                sync(assets = listOf(asset(1), asset(2)), albums = listOf(album(9)), entries = entries.toList())

            suspend fun count() = library.album()?.count
            brings(entry(9, 1))
            albums(told(9, count = 3, role = "owner"))
            answers["GET /api/albums/$album/assets"] = { answer(500, "") }
            library.refresh()
            val key = longArrayOf(library.key(2))
            library.change(listOf(AlbumChange.Add(album, key)))
            library.status.first { it.waiting == 0 }
            assertEquals(4, count())
            albums(told(9, count = 4, role = "owner"))
            brings(entry(9, 1), entry(9, 2))
            library.refresh()
            assertEquals(4, count())

            library.change(listOf(AlbumChange.Remove(album, key)))
            library.status.first { it.waiting == 0 }
            assertEquals(3, count())
            albums(told(9, count = 3, role = "owner"))
            library.refresh()
            assertEquals("the sync did not bring that yet", 3, count())
        }

    @Test
    fun `an album of which only a part could be read counts each photo once`() =
        test { library ->
            sync(assets = listOf(asset(1)))
            albums(told(9, count = 5, role = "contributor"))
            answers["GET /api/albums/$album/assets"] = { request ->
                val isFirst = request.url.queryParameter("offset") == "0"
                if (isFirst) answer(200, items(ownItem(1), seenItem(2), hasMore = true)) else answer(500, "")
            }
            library.refresh()
            library.open()
            assertEquals(5 to false, library.album()?.let { it.count to it.isRead })
        }

    @Test
    fun `the owner takes out what others added`() =
        test { library ->
            sync(assets = listOf(asset(1)), albums = listOf(album(9)), entries = listOf(entry(9, 1)))
            albums(told(9, count = 3, role = "owner", cover = 2))
            entries(ownItem(1), seenItem(2, canRemove = true), seenItem(3, canRemove = true))
            library.refresh()
            assertEquals("as the server counts them", 3, library.album()?.count)
            library.open()
            assertEquals(3, library.album()?.count)
            val shown = library.shown()
            assertEquals(listOf(true, true, true), shown.all.map { shown.entry(it)?.canRemove })
            assertTrue("the newest is Ben's", checkNotNull(library.album()?.cover).key >= ALBUM_KEYS)

            takesChanges = false
            library.change(listOf(AlbumChange.Remove(album, shown.keys)))

            assertEquals(0, library.shown().size)
            assertEquals(0, library.album()?.count)
            assertEquals(1, library.shown(TimelineView.LIBRARY).size)
            val queued = store().use { Changes(it).next() }
            assertEquals(setOf(id(1), id(2), id(3)), queued?.assetIds?.toSet())
        }

    @Test
    fun `what others show can be put into no other album`() =
        test { library ->
            sync(albums = listOf(album(8)))
            albums(told(9, count = 1), told(8, role = "owner", members = 0))
            entries(seenItem(2))
            library.refresh()
            library.open()
            val key = library.shown().key(0)
            library
                .change(listOf(AlbumChange.Add(id(8), longArrayOf(key)), AlbumChange.Remove(id(8), longArrayOf(key))))
            library.change(Change.FAVOURITE, longArrayOf(key))
            library.change(Change.TRASH, longArrayOf(key))
            assertEquals(0, library.status.value.waiting)
            assertEquals(1, library.shown().size)
        }

    @Test
    fun `a photo that comes into a library of the user shows once`() =
        test { library ->
            sync(albums = listOf(album(9)))
            albums(told(9, count = 1, role = "owner"))
            entries(seenItem(2, canRemove = true))
            library.refresh()
            library.open()
            assertTrue(library.shown().isOnlyInAlbum(0))

            sync(assets = listOf(asset(2)), entries = listOf(entry(9, 2)))
            library.refresh()

            val shown = library.shown()
            assertEquals(1, shown.size)
            assertFalse(shown.isOnlyInAlbum(0))
            assertEquals(1, library.album()?.count)
        }

    @Test
    fun `the user's own smart album can be renamed and deleted, and nothing taken out of it`() =
        test { library ->
            sync(assets = listOf(asset(1)))
            albums(told(9, name = "Best of", count = 1, role = "owner", members = 0, smart = true))
            entries(ownItem(1, canRemove = false))
            library.refresh()
            library.open()
            assertEquals(AlbumEntry(null, canRemove = false, canSave = true), library.shown().entry(0))
            takesChanges = false

            library.change(listOf(AlbumChange.Rename(album, "The best")))
            assertEquals("The best", library.album()?.name)
            library.change(listOf(AlbumChange.Delete(album)))
            assertNull(library.album())
        }

    @Test
    fun `the owner chooses what others added for the cover, until the server says otherwise`() =
        test { library ->
            sync(assets = listOf(asset(1)), albums = listOf(album(9)), entries = listOf(entry(9, 1)))

            fun tell(
                cover: Int,
                chosen: Boolean,
            ) = albums(
                told(9, count = 2, role = "owner", cover = cover, coverInLibrary = cover == 1, coverChosen = chosen),
            )
            tell(cover = 1, chosen = false)
            entries(ownItem(1), seenItem(2, canRemove = true))
            library.refresh()
            library.open()
            val shown = library.shown()
            val (theirs, own) =
                shown.keys.partition { it >= ALBUM_KEYS }.let {
                    it.first.single() to it.second.single()
                }

            suspend fun cover() = library.album()?.let { it.cover?.key to it.isCoverChosen }
            takesChanges = false
            assertTrue(library.change(listOf(AlbumChange.Cover(album, theirs))))
            assertEquals(theirs to true, cover())
            assertEquals(listOf(id(2)), store().use { Changes(it).next() }?.assetIds)

            takesChanges = true
            tell(cover = 2, chosen = true)
            library.refresh()
            library.status.first { it.waiting == 0 }
            library.refresh()
            assertEquals(theirs to true, cover())
            library.change(listOf(AlbumChange.Cover(album, theirs)))
            assertEquals("it is already", 0, library.status.value.waiting)

            tell(cover = 1, chosen = false)
            library.refresh()
            assertEquals("chosen anew elsewhere", own to false, cover())
        }

    @Test
    fun `a cover chosen elsewhere shows before the album is opened`() =
        test { library ->
            sync(
                assets = listOf(asset(1), asset(3)),
                albums = listOf(album(9)),
                entries = listOf(entry(9, 1), entry(9, 3)),
            )
            albums(told(9, count = 3, role = "owner", cover = 1, coverInLibrary = true, coverChosen = true))
            library.refresh()
            assertEquals(library.key(1) to true, library.album()?.let { it.cover?.key to it.isCoverChosen })

            albums(told(9, count = 3, role = "owner", cover = 2, coverChosen = true))
            library.refresh()
            val album = checkNotNull(library.album())
            assertTrue("one of somebody else", checkNotNull(album.cover).key >= ALBUM_KEYS && album.isCoverChosen)
        }

    @Test
    fun `an album of others goes by what was added last as the server tells it`() =
        test { library ->
            sync(assets = listOf(asset(1, taken = "2024-05-03T12:00:00"), asset(5)))
            albums(told(9, count = 3, role = "contributor"))
            val all =
                listOf(
                    seenItem(2, taken = "2024-05-01T12:00:00"),
                    seenItem(3, taken = "2024-05-02T12:00:00"),
                    ownItem(1),
                )
            entries(*all.toTypedArray())
            library.refresh()
            library.open()
            val (second, third, first) = library.shown().keys.toList()

            suspend fun shown(order: AlbumOrder) = library.shown(TimelineView.Album(album, order)).keys.toList()
            assertEquals("the latest first", listOf(first, third, second), shown(AlbumOrder.NEWEST))

            answers["GET /api/albums/$album/assets"] = {
                val isByAdded = it.url.queryParameter("order") == "added"
                val offset = checkNotNull(it.url.queryParameter("offset")).toInt()
                val told = if (isByAdded) listOf(all[1], all[2], all[0]) else all
                answer(200, items(*told.drop(offset).take(2).toTypedArray(), hasMore = offset == 0))
            }
            asked.clear()
            assertNull(library.reading(album, AlbumOrder.ADDED).first())
            assertEquals(listOf(third, first, second), shown(AlbumOrder.ADDED))
            assertEquals("page by page", 2, asked.count { "order=added" in it })
            assertEquals("the rest stays by time", listOf(second, third, first), shown(AlbumOrder.OLDEST))
            assertEquals(
                3,
                library.shown(TimelineView.Album(album, AlbumOrder.ADDED)).let { added ->
                    added.all.count { added.entry(it) != null }
                },
            )

            takesChanges = false
            library.change(listOf(AlbumChange.Add(album, longArrayOf(library.key(5)))))
            assertEquals("on its way", listOf(library.key(5), third, first, second), shown(AlbumOrder.ADDED))
        }

    @Test
    fun `an order that cannot be read keeps the photos there`() =
        test { library ->
            albums(told(9, count = 1))
            answers["GET /api/albums/$album/assets"] = {
                if (it.url.queryParameter("order") == "added") answer(500, "") else answer(200, items(seenItem(2)))
            }
            library.refresh()
            assertTrue(library.reading(album, AlbumOrder.ADDED).first() is ApiException.Unexpected)
            assertEquals(1, library.shown(TimelineView.Album(album, AlbumOrder.ADDED)).size)
        }

    @Test
    fun `the order of an album outlasts the list of albums`() =
        test { library ->
            albums(told(9, count = 1))
            library.refresh()
            assertTrue(library.setOrder(album, AlbumOrder.NEWEST))
            assertEquals(AlbumOrder.NEWEST, library.album()?.order)
            albums(told(9, name = "Other", count = 2))
            library.refresh()
            assertEquals("Other" to AlbumOrder.NEWEST, library.album()?.let { it.name to it.order })
            assertEquals(0, library.status.value.waiting)
        }

    @Test
    fun `a list that does not come is no reason not to sync`() {
        albums(told(9, name = "Ben's", count = 1))
        test { it.refresh() }
        sync(assets = listOf(asset(1)))
        answers["GET /api/albums"] = { answer(500, "") }
        test { library ->
            library.refresh()
            assertNull(library.status.value.problem)
            assertEquals(1, library.shown(TimelineView.LIBRARY).size)
            assertEquals("stays as it was", "Ben's", library.album()?.name)
        }
    }

    @Test
    fun `a new name and cover show until the list that tells of them comes`() =
        test { library ->
            sync(assets = listOf(asset(1)))
            val list = told(9, name = "Lake", count = 2, role = "owner", smart = true, cover = 1, coverInLibrary = true)
            albums(list)
            entries(ownItem(1), seenItem(2))
            library.refresh()
            library.open()
            val (own, theirs) = library.key(1) to library.shown().keys.single { it >= ALBUM_KEYS }

            suspend fun shown() = library.album()?.let { Triple(it.name, it.cover?.key, it.isCoverChosen) }
            answers["GET /api/albums"] = { answer(500, "") }
            library.change(listOf(AlbumChange.Rename(album, "Sea"), AlbumChange.Cover(album, theirs)))
            library.status.first { it.waiting == 0 }
            repeat(2) {
                library.refresh()
                assertNull(library.status.value.problem)
                assertEquals(Triple("Sea", theirs, true), shown())
            }
            albums(list)
            library.refresh()
            assertEquals("the server has the last word", Triple("Lake", own, false), shown())

            answers["GET /api/albums"] = { answer(500, "") }
            library.change(listOf(AlbumChange.Delete(album)))
            library.status.first { it.waiting == 0 }
            library.refresh()
            assertNull(library.album())
            albums(list)
            library.refresh()
            assertNotNull(library.album())
        }

    @Test
    fun `what was put into an album or taken out shows until the album can be read`() =
        test { library ->
            sync(assets = listOf(asset(1)))
            albums(told(9, count = 1, role = "contributor"), told(10, count = 1, role = "contributor"))
            entries(seenItem(2, canRemove = true))
            entries(seenItem(3), album = 10)
            library.refresh()
            library.open()
            library.open(id(10))
            val (own, theirs) = library.key(1) to library.shown().key(0)
            val other = TimelineView.Album(id(10))
            val before = library.shown(other).keys.toList()

            answers["GET /api/albums/$album/assets"] = { answer(500, "") }
            library.change(listOf(AlbumChange.Add(album, longArrayOf(own))))
            library.change(listOf(AlbumChange.Remove(album, longArrayOf(theirs))))
            library.change(listOf(AlbumChange.Add(id(10), longArrayOf(own))))
            library.status.first { it.waiting == 0 }
            repeat(2) {
                library.refresh()
                assertNull(library.status.value.problem)
                assertEquals(listOf(own), library.shown().keys.toList())
            }
            assertEquals("the other one was read, without it", before, library.shown(other).keys.toList())

            entries(seenItem(2, canRemove = true))
            library.refresh()
            assertEquals("the server has the last word", listOf(theirs), library.shown().keys.toList())
        }

    @Test
    fun `an album that cannot be read says so and is asked for again after the next sync`() =
        test { library ->
            albums(told(9, count = 1))
            library.refresh()
            answers["GET /api/albums/$album/assets"] = { answer(500, "") }
            val problems = Channel<ApiException?>(Channel.UNLIMITED)
            coroutineScope {
                val reading = launch { library.reading(album).collect(problems::send) }
                assertTrue(problems.receive() is ApiException.Unexpected)
                assertEquals(false, library.album()?.isRead)
                entries(seenItem(2))
                library.refresh()
                assertNull(problems.receive())
                assertEquals(1, library.shown().size)
                reading.cancel()
            }
        }

    @Test
    fun `what was opened before is read again once the list tells of a change`() =
        test { library ->
            albums(told(9, count = 1), told(10, count = 1))
            entries(seenItem(2))
            entries(seenItem(5), album = 10)
            library.refresh()
            library.open()
            entries(seenItem(2), seenItem(3))
            asked.clear()
            library.refresh()
            assertTrue("nothing tells of one", asked.none { it.startsWith("GET /api/albums/") })

            albums(told(9, count = 2), told(10, count = 2))
            library.refresh()
            library.timeline(inAlbum).first { it.size == 2 }
            assertTrue("nobody opened the other", asked.none { it.startsWith("GET /api/albums/${id(10)}") })
        }

    @Test
    fun `an album that changed while it was read is read again`() =
        test { library ->
            albums(told(9, count = 1))
            entries(seenItem(2))
            library.refresh()
            library.open()

            val (isAsked, goesOn) = List(2) { CountDownLatch(1) }
            answers["GET /api/albums/$album/assets"] = {
                entries(seenItem(2), seenItem(3), seenItem(4))
                isAsked.countDown()
                goesOn.await()
                answer(200, items(seenItem(2), seenItem(3)))
            }
            albums(told(9, count = 2))
            library.refresh()
            // The answer on its way knows nothing of the third.
            withContext(Dispatchers.IO) { isAsked.await() }
            albums(told(9, count = 3))
            library.refresh()
            goesOn.countDown()
            library.timeline(inAlbum).first { it.size == 3 }
        }

    @Test
    fun `an album without others is not asked for`() =
        test { library ->
            sync(assets = listOf(asset(1)), albums = listOf(album(9)), entries = listOf(entry(9, 1)))
            albums(told(9, count = 1, role = "owner", members = 0))
            library.refresh()
            assertNull(library.open())
            assertTrue(asked.none { it.startsWith("GET /api/albums/") })
            assertNull("all is as in any album", library.shown().entry(0))
        }

    @Test
    fun `what others added leaves the user's album with the last of them`() =
        test { library ->
            sync(assets = listOf(asset(1)), albums = listOf(album(9)), entries = listOf(entry(9, 1)))
            albums(told(9, count = 2, role = "owner", members = 1))
            entries(ownItem(1), seenItem(2, canRemove = true))
            library.refresh()
            library.open()
            assertEquals(2, library.shown().size)

            albums(told(9, count = 1, role = "owner", members = 0))
            entries(ownItem(1))
            library.refresh()
            library.open()
            assertEquals(1, library.album()?.count)
            assertEquals(1, library.shown().size)

            albums(told(9, count = 2, role = "owner", members = 1))
            library.refresh()
            assertEquals("somebody new has yet to be asked for", false, library.album()?.isRead)
        }

    @Test
    fun `saves the file of a photo where the album allows it`() =
        test { library ->
            albums(told(9, count = 1))
            entries(seenItem(2, canDownload = true))
            library.refresh()
            library.open()
            val key = library.shown().key(0)
            val route = "GET /api/albums/$album/assets/${id(2)}/original"
            val directory = folder.newFolder()

            fun download(
                name: String,
                type: String = "image/heic",
            ) = answer(200, "file", "Content-Type" to type, "Content-Disposition" to "attachment; filename=\"$name\"")

            var bytes = 0L
            answers[route] = { download("${id(2)}.heic") }
            val saved = checkNotNull(library.saveShared(key, directory, {}) { bytes = it })
            assertEquals(
                Triple("${id(2)}.heic", "file", "image/heic"),
                Triple(saved.file.name, saved.file.readText(), saved.mimeType),
            )
            assertEquals(4, bytes)
            saved.file.delete()

            fun fails(expected: Class<out ApiException>) =
                assertThrows(expected) { runBlocking { library.saveShared(key, directory, {}) { } } }

            // The part of a trimmed video is made when somebody first asks.
            var waits = 0
            answers[route] = {
                if (waits == 0) answer(404, """{"error":"not_ready","message":""}""") else download("${id(2)}.mp4")
            }
            assertEquals("${id(2)}.mp4", library.saveShared(key, directory, { waits += 1 }) { }?.file?.name)
            assertEquals(1, waits)
            directory.listFiles()?.forEach { it.delete() }

            answers[route] = { download("../../evil") }
            fails(ApiException.Unexpected::class.java)
            answers[route] = { answer(200, "<html>Sign in</html>", "Content-Type" to "text/html") }
            fails(ApiException.Unexpected::class.java)
            answers[route] = { answer(403, """{"error":"downloads_not_allowed","message":""}""") }
            fails(ApiException.Refused::class.java)
            answers[route] = { answer(404, """{"error":"asset_not_found","message":""}""") }
            assertNull(library.saveShared(key, directory, {}) { })
            assertEquals("nothing is left of any", 0, directory.listFiles()?.size)
        }
}
