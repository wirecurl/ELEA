package elea.store

import elea.media.Access
import elea.media.CAMERA_FOLDER
import elea.media.Clip
import elea.media.Clock
import elea.media.FakePhone
import elea.media.FileHash
import elea.media.MediaAccess
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.PRIMARY
import elea.media.hashed
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

class PhoneTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val clock = Clock(at("2024-05-01T10:00:00"))
    private val media = FakePhone(clock)
    private val revision = MutableStateFlow(0L)
    private var folders = setOf(CAMERA_FOLDER)
    private lateinit var database: Database
    private lateinit var phone: Phone

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        phone = Phone(database, revision, { revision.update { it + 1 } }, clock) { ZoneId.of("Europe/Berlin") }
        apply(page(libraries = listOf(library(), library(SHARED, "shared"))))
    }

    @After
    fun close() = database.close()

    private fun at(text: String) = LocalDateTime.parse(text).toInstant(ZoneOffset.UTC).toEpochMilli()

    private fun apply(page: String) = Mirror(database).apply(parsed(page), sync = 1)

    private fun update() = runBlocking { phone.update(media, folders) }

    private fun timeline(scope: Scope = Scope.ALL) = database.scan { readTimeline(it, TimelineView.LIBRARY, scope) }

    /** The timeline as names of files and ids of assets. */
    private fun shown(scope: Scope = Scope.ALL): List<String> {
        val timeline = timeline(scope)
        return (0 until timeline.size).map { name(timeline.key(it)) }
    }

    private fun name(key: Long): String =
        database.look { connection ->
            connection
                .query(
                    """
                    SELECT id FROM assets WHERE key = ?1
                    UNION ALL SELECT name FROM phone_files WHERE key = ?1 AND asset_key IS NULL
                    """,
                    key,
                ) { it.getText(0) }
                .single()
        }

    private fun keyOf(name: String) = timeline().let { timeline -> timeline.key(shown().indexOf(name)) }

    private fun content(text: String) = text.byteInputStream().hashed { }.sha256

    /** An asset with files of these contents. */
    private fun assetOf(
        number: Int,
        vararg contents: String,
        taken: String = "2024-05-01T12:00:00",
        library: String = PERSONAL,
        archived: Boolean = false,
        trashedAt: String? = null,
        roles: List<String> = contents.map { "photo" },
        live: Boolean? = null,
    ) = asset(
        number,
        taken = taken,
        library = library,
        archived = archived,
        trashedAt = trashedAt,
        live = live,
        resources =
            contents.mapIndexed { index, text ->
                resource(
                    number + 0x1000 * (index + 1),
                    role = roles[index],
                    sha256 = content(text),
                    size = text.length,
                    raw = text.endsWith(".dng"),
                )
            },
    )

    /** The server says that it has no file whose photo has disappeared. */
    private fun serverHasNone() =
        runBlocking { PhoneFilesAtServer(database, { emptySet() }, {}, {}).settle { emptySet() } }

    private fun arrives(vararg assets: String) = apply(page(assets = assets.toList()))

    /** As the backup tells what it has read. */
    private fun learn(
        key: MediaKey,
        text: String,
    ) = runBlocking {
        val modified = media.modifiedSeconds(key)
        phone.learn(listOf(FileHash(key, text.length.toLong(), modified, content(text), modified * 1000 + 60_000)))
    }

    @Test
    fun `what is only on the phone stands among the photos of the server by the wall clock`() {
        arrives(asset(1, taken = "2024-05-01T12:00:00"), asset(2, taken = "2024-05-01T08:00:00"))
        media.add("new.jpg", taken = at("2024-05-01T13:00:00"))
        media.add("between.jpg", taken = at("2024-05-01T09:00:00"))
        media.add("old.jpg", taken = at("2020-05-01T09:00:00"))
        update()

        assertEquals(listOf("new.jpg", id(1), "between.jpg", id(2), "old.jpg"), shown())
        val timeline = timeline()
        assertEquals(
            listOf(true, false, true, false, true),
            (0 until timeline.size).map(timeline::isOnlyOnPhone),
        )
        assertEquals(listOf(4, 1), timeline.months.map { it.count })
        assertEquals(4f / 3, timeline.ratio(0))
        assertNull(timeline.thumbhash(0))
    }

    @Test
    fun `a file without a date stands where the server will put it, at the media store's time in UTC`() {
        clock.millis = at("2024-05-01T10:00:00") + 700
        media.add("screenshot.png")
        update()

        assertEquals(at("2024-05-01T10:00:00"), timeline().takenAt(0))
    }

    @Test
    fun `is part of what is the user's own, not of what is shared or lies in other views`() {
        media.add("a.jpg")
        update()

        assertEquals(listOf("a.jpg"), shown(Scope.PERSONAL))
        assertEquals(emptyList<String>(), shown(Scope.SHARED))
        for (view in listOf(TimelineView.FAVOURITES, TimelineView.ARCHIVE, TimelineView.TRASH)) {
            assertEquals(0, database.scan { readTimeline(it, view) }.size)
        }
        assertEquals(0, database.scan { readTimeline(it, TimelineView.LIBRARY, subject = Subject(place = 7)) }.size)
    }

    @Test
    fun `filters without a text find it as well, unless it cannot be what they ask for`() {
        media.add("old.jpg", taken = at("2023-05-01T12:00:00"))
        media.add("new.jpg", taken = at("2024-05-01T09:00:00"))
        media.add("clip.mp4", kind = MediaKind.VIDEO, taken = at("2024-05-01T08:00:00"))
        update()

        fun found(query: SearchQuery): List<String> {
            val timeline = database.scan { readMatching(it, query) }
            return (0 until timeline.size).map { name(timeline.key(it)) }
        }
        assertEquals(listOf("new.jpg", "old.jpg"), found(SearchQuery("", kind = Kind.IMAGE)))
        assertEquals(listOf("clip.mp4"), found(SearchQuery("", Scope.PERSONAL, Kind.VIDEO)))
        assertEquals(listOf("old.jpg"), found(SearchQuery("", to = LocalDate.of(2023, 12, 31))))
        for (none in listOf(
            SearchQuery("", Scope.SHARED),
            SearchQuery("", favourites = true),
            SearchQuery("", archived = true),
            SearchQuery("", subject = Subject(place = 7)),
            SearchQuery("", subject = Subject(labels = LabelFilter(unrated = true))),
        )) {
            assertEquals(emptyList<String>(), found(none))
        }
    }

    @Test
    fun `a file the server has is not shown again, wherever the server has it`() {
        arrives(
            assetOf(1, "personal"),
            assetOf(2, "in shared", library = SHARED),
            assetOf(3, "in archive", archived = true),
            assetOf(4, "in the trash", trashedAt = "2024-06-02T00:00:00Z"),
            assetOf(5, "original", "edited!", roles = listOf("photo", "fullSizePhoto")),
        )
        listOf("personal", "in shared", "in archive", "in the trash", "edited!").forEach {
            media.add("$it.jpg", it.toByteArray())
        }
        media.add("other.jpg", "another".toByteArray())
        update()

        assertEquals(setOf(id(1), id(2), id(5), "other.jpg"), shown().toSet())
    }

    @Test
    fun `reads only files that may be the server's`() {
        arrives(assetOf(1, "0123456789"))
        val same = media.add("same size.jpg", "abcdefghij".toByteArray())
        media.add("other size.jpg", "abc".toByteArray())
        update()
        media.opened.clear()
        update()
        assertEquals(emptyList<MediaKey>(), media.opened)

        media.change(same, "0123456789".toByteArray(), modifiedSeconds = clock.millis / 1000 + 5)
        update()
        assertEquals(setOf(id(1), "other size.jpg"), shown().toSet())
    }

    @Test
    fun `an upload that arrives takes the place of its file, and its key`() {
        val key = media.add("a.jpg", "a".toByteArray(), taken = at("2024-05-01T12:00:00"))
        media.add("b.jpg", "bb".toByteArray(), taken = at("2024-05-01T11:00:00"))
        update()
        val before = timeline()
        learn(key, "a")
        arrives(assetOf(1, "a"))

        val after = timeline()
        assertEquals(listOf(id(1), "b.jpg"), shown())
        assertEquals((0..1).map(before::key), (0..1).map(after::key))
        assertEquals((0..1).map(before::takenAt), (0..1).map(after::takenAt))
        assertTrue(before.isOnlyOnPhone(0))
        assertFalse(after.isOnlyOnPhone(0))
        assertNotEquals(before.version(0), after.version(0))
    }

    @Test
    fun `later pages leave the key alone, and other assets get keys of their own`() {
        media.add("a.jpg", "a".toByteArray())
        media.add("b.jpg", "bb".toByteArray())
        update()
        val key = keyOf("a.jpg")
        learn(media.key("a.jpg"), "a")
        arrives(assetOf(1, "a"), asset(2), asset(3))
        arrives(assetOf(1, "a", archived = true), assetOf(1, "a"))

        assertEquals(key, keyOf(id(1)))
        assertEquals(setOf(id(1), id(2), id(3), "b.jpg"), shown().toSet())
        assertEquals(4, (0 until 4).map(timeline()::key).toSet().size)
    }

    @Test
    fun `a file whose content is not read yet is not shown next to its asset for a moment`() {
        media.add("a.jpg", "a".toByteArray())
        update()
        val key = keyOf("a.jpg")
        arrives(assetOf(1, "a"))
        assertEquals(listOf(id(1)), shown())
        update()
        assertEquals(listOf(id(1)), shown())
        assertEquals(keyOf(id(1)), runBlocking { phone.successor(key) })
    }

    @Test
    fun `a file of the same size as something on the server comes back once it is read`() {
        media.add("a.jpg", "a".toByteArray())
        update()
        arrives(assetOf(1, "b"))
        assertEquals(listOf(id(1)), shown())
        update()

        assertEquals(setOf(id(1), "a.jpg"), shown().toSet())
    }

    @Test
    fun `an edited file is an entry of its own until the edit is on the server`() {
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        learn(file, "a")
        arrives(assetOf(1, "a"))
        val asset = keyOf(id(1))
        clock.millis += 60_000
        media.change(file, "edited".toByteArray(), modifiedSeconds = clock.millis / 1000)
        update()

        assertEquals(setOf(id(1), "a.jpg"), shown().toSet())
        assertEquals(asset, keyOf(id(1)))
        val edited = keyOf("a.jpg")
        assertNotEquals(asset, edited)

        learn(file, "edited")
        arrives(assetOf(1, "a", "edited", roles = listOf("photo", "fullSizePhoto")))
        assertEquals(listOf(id(1)), shown())
        assertEquals(asset, runBlocking { phone.successor(edited) })
    }

    @Test
    fun `a file that is not backed up keeps its key through edits and shows them`() {
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        val before = timeline()
        clock.millis += 60_000
        media.change(file, "edited".toByteArray(), modifiedSeconds = clock.millis / 1000)
        update()

        assertEquals(before.key(0), timeline().key(0))
        assertNotEquals(before.version(0), timeline().version(0))
    }

    @Test
    fun `the phone's copy never brings back the time that was corrected`() {
        val file = media.add("a.jpg", "sunset".toByteArray())
        update()
        val key = keyOf("a.jpg")
        learn(file, "sunset")
        arrives(assetOf(1, "sunset"))
        val changes = Changes(database)

        changes.enqueue(Correction.SetTime(LocalDateTime.parse("1999-12-31T23:59:59"), null), longArrayOf(key))

        fun shows(why: String) =
            assertEquals(
                why,
                listOf(key to at("1999-12-31T23:59:59")),
                timeline().let { listOf(it.key(0) to it.takenAt(0)) },
            )
        shows("queued")

        media.version = "2"
        update()
        learn(file, "sunset")
        shows("read anew by the phone")
        changes.sent(checkNotNull(changes.next()).id)
        Mirror(database).apply(
            parsed(page(assets = listOf(assetOf(1, "sunset", taken = "1999-12-31T23:59:59")))),
            changes.beginSync(),
        )
        update()
        shows("corrected on the server")
    }

    @Test
    fun `renaming or moving a file to another folder of the backup changes nothing`() {
        folders = setOf(CAMERA_FOLDER, "Pictures/Trip/")
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        val key = keyOf("a.jpg")
        media.change(file, folder = "Pictures/Trip/", name = "b.jpg")
        update()
        assertEquals(key, keyOf("b.jpg"))

        media.change(file, folder = "Pictures/WhatsApp/")
        update()
        assertEquals(emptyList<String>(), shown())
    }

    @Test
    fun `a deleted file is gone, its asset is not`() {
        val kept = media.add("a.jpg", "a".toByteArray())
        val gone = media.add("b.jpg", "bb".toByteArray())
        update()
        learn(kept, "a")
        arrives(assetOf(1, "a"))
        media.delete(kept)
        media.delete(gone)
        update()

        assertEquals(listOf(id(1)), shown())
    }

    @Test
    fun `new files never get the key an asset took over`() {
        val first = media.add("a.jpg", "a".toByteArray())
        update()
        learn(first, "a")
        arrives(assetOf(1, "a"))
        media.delete(first)
        media.add("b.jpg", "bb".toByteArray())
        update()

        assertEquals(setOf(id(1), "b.jpg"), shown().toSet())
        assertEquals(2, (0..1).map(timeline()::key).toSet().size)
    }

    @Test
    fun `a photo deleted from the server for good is only on the phone again`() {
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        val key = keyOf("a.jpg")
        learn(file, "a")
        arrives(assetOf(1, "a"))
        apply(page(tombstones = listOf(gone("asset", id(1)))))
        serverHasNone()

        assertEquals(key, keyOf("a.jpg"))
    }

    @Test
    fun `a file stays joined while the other library has a copy`() {
        media.add("a.jpg", "a".toByteArray())
        arrives(assetOf(1, "a"), assetOf(2, "a", library = SHARED))
        update()
        assertEquals(listOf(id(2)), shown())
        apply(page(tombstones = listOf(gone("asset", id(2)))))
        assertEquals(listOf(id(1)), shown())
        apply(page(tombstones = listOf(gone("asset", id(1)))))
        serverHasNone()
        assertEquals(listOf("a.jpg"), shown())
    }

    @Test
    fun `follows a file that moves to another asset or is taken from one`() {
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        learn(file, "a")
        arrives(assetOf(1, "a"))
        val taken = keyOf(id(1))
        arrives(assetOf(1, "x"), assetOf(2, "y", "a"))
        assertEquals(setOf(id(1), id(2)), shown().toSet())
        assertEquals(taken, keyOf(id(1)))

        arrives(assetOf(2, "y"))
        assertEquals(setOf(id(1), id(2), "a.jpg"), shown().toSet())
        assertEquals(3, (0..2).map(timeline()::key).toSet().size)
    }

    @Test
    fun `the same file twice on the phone is one entry, and deleting it means both`() {
        media.add("a.jpg", "same".toByteArray())
        media.add("copy.jpg", "same".toByteArray())
        media.add("other.jpg", "else".toByteArray())
        update()

        assertEquals(2, shown().size)
        val key = timeline().let { timeline -> (0 until 2).map(timeline::key).first { name(it) != "other.jpg" } }
        val files = runBlocking { phone.filesOf(longArrayOf(key)) }
        assertEquals(setOf("a.jpg", "copy.jpg"), files.map { it.name }.toSet())

        arrives(assetOf(1, "same"))
        assertEquals(setOf(id(1), "other.jpg"), shown().toSet())
        assertEquals(key, keyOf(id(1)))
    }

    @Test
    fun `a copy found out later leads to the entry that stays`() {
        repeat(40) { media.add("many $it.jpg", "a".repeat(it + 10).toByteArray()) }
        val first = media.add("a.jpg", "same".toByteArray())
        val copy = media.add("copy.jpg", "same".toByteArray())
        runBlocking { phone.update(media, folders) }
        val keys = database.look { it.query("SELECT key FROM phone_files WHERE size = 4") { row -> row.getLong(0) } }
        assertEquals(1, shown().count { it == "a.jpg" || it == "copy.jpg" })
        assertEquals(keys.max(), runBlocking { phone.successor(keys.min()) })
        assertNull(runBlocking { phone.successor(keys.max()) })
        assertNotEquals(first, copy)
    }

    @Test
    fun `a photo and its RAW or clip are one entry, as on the server`() {
        media.add("a.jpg", "a".toByteArray(), mimeType = "image/jpeg")
        media.add("a.dng", "a.dng".toByteArray(), mimeType = "image/x-adobe-dng")
        media.add("a.mov", "clip".toByteArray(), kind = MediaKind.VIDEO, mimeType = "video/quicktime")
        media.add("b.dng", "another b.dng".toByteArray(), mimeType = "image/x-adobe-dng")
        media.add("a.mp4", "a film".toByteArray(), kind = MediaKind.VIDEO, mimeType = "video/mp4")
        update()

        assertEquals(setOf("a.jpg", "b.dng", "a.mp4"), shown().toSet())
        val key = keyOf("a.jpg")
        assertEquals(
            setOf("a.jpg", "a.dng", "a.mov"),
            runBlocking { phone.filesOf(longArrayOf(key)) }.map { it.name }.toSet(),
        )

        learn(media.key("a.jpg"), "a")
        learn(media.key("a.dng"), "a.dng")
        arrives(assetOf(1, "a.dng", "a"))
        assertEquals(setOf(id(1), "b.dng", "a.mp4"), shown().toSet())
    }

    private fun live(): Set<String> {
        val timeline = timeline()
        return (0 until timeline.size).filter(timeline::isLive).map { name(timeline.key(it)) }.toSet()
    }

    private fun video(key: Long) = runBlocking { phone.video(key) }

    @Test
    fun `a photo with motion plays its clip, from inside of it or next to it`() {
        val clip = Clip(700, 300)
        media.add("motion.jpg", clip = clip)
        media.add("pair.heic", mimeType = "image/heic")
        media.add("pair.mov", kind = MediaKind.VIDEO, mimeType = "video/quicktime")
        media.add("raw.jpg", mimeType = "image/jpeg")
        media.add("raw.dng", mimeType = "image/x-adobe-dng")
        media.add("film.mp4", kind = MediaKind.VIDEO, mimeType = "video/mp4")
        media.add("alone.mov", kind = MediaKind.VIDEO, mimeType = "video/quicktime")
        media.add("still.jpg")
        update()

        assertEquals(setOf("motion.jpg", "pair.heic"), live())
        val inside = checkNotNull(video(keyOf("motion.jpg")))
        assertEquals(media.key("motion.jpg") to clip, inside.media to inside.clip)
        val next = checkNotNull(video(keyOf("pair.heic")))
        assertEquals(Triple(media.key("pair.mov"), MediaKind.VIDEO, null), Triple(next.media, next.kind, next.clip))
        assertEquals("film.mp4", video(keyOf("film.mp4"))?.name)
        assertEquals("alone.mov", video(keyOf("alone.mov"))?.name)
        assertNull(video(keyOf("raw.jpg")))
        assertNull(video(keyOf("still.jpg")))
        assertNull(video(4711))
    }

    @Test
    fun `an edit in place takes or brings a clip`() {
        val file = media.add("a.jpg", clip = Clip(700, 300))
        update()
        assertEquals(setOf("a.jpg"), live())

        media.change(file, "cropped".toByteArray(), clip = null)
        update()
        assertEquals(emptySet<String>(), live())
        assertNull(video(keyOf("a.jpg")))

        media.change(file, "restored, all".toByteArray(), clip = Clip(5, 8))
        update()
        assertEquals(Clip(5, 8), video(keyOf("a.jpg"))?.clip)
    }

    @Test
    fun `clips of many files are found after the files are there`() {
        repeat(40) { media.add("$it.jpg", clip = if (it % 2 == 0) Clip(10, 20) else null) }
        update()
        assertEquals(20, live().size)
    }

    @Test
    fun `what the server has plays from the phone while the phone has the same file`() {
        val motion = media.add("motion.jpg", "motion".toByteArray(), clip = Clip(700, 300))
        media.add("pair.mov", "pair.mov".toByteArray(), kind = MediaKind.VIDEO, mimeType = "video/quicktime")
        media.add("old.mov", "old.mov".toByteArray(), kind = MediaKind.VIDEO, mimeType = "video/quicktime")
        val film = media.add("film.mp4", "film.mp4".toByteArray(), kind = MediaKind.VIDEO, mimeType = "video/mp4")
        arrives(
            assetOf(1, "motion", live = true),
            assetOf(
                2,
                "pair.heic",
                "old.mov",
                "pair.mov",
                roles = listOf("photo", "pairedVideo", "fullSizePairedVideo"),
            ),
            assetOf(3, "elsewhere", live = true),
        )
        update()

        fun key(number: Int) =
            database
                .look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }
                .single()
        assertEquals(setOf(id(1), id(2), id(3)), live())
        assertEquals(motion to Clip(700, 300), video(key(1))?.let { it.media to it.clip })
        assertEquals("of the edit", "pair.mov", video(key(2))?.name)
        assertNull("which only the server can play", video(key(3)))
        assertEquals(film, video(keyOf("film.mp4"))?.media)

        media.change(motion, "motion, cropped".toByteArray(), clip = Clip(1, 2))
        update()
        assertNull("the edit is another photo", video(key(1)))
    }

    @Test
    fun `without permission nothing is left, with a selection only that`() {
        val first = media.add("a.jpg")
        media.add("b.jpg")
        update()
        media.access = MediaAccess(Access.NONE, Access.NONE, locations = false)
        update()
        assertEquals(emptyList<String>(), shown())

        media.access = MediaAccess(Access.SELECTED, Access.SELECTED, locations = false)
        update()
        assertEquals(setOf("a.jpg", "b.jpg"), shown().toSet())
        // Another selection leaves the media store's generation as it is.
        media.delete(first)
        media.generation--
        update()
        assertEquals(listOf("b.jpg"), shown())
    }

    @Test
    fun `files of assets are found again once the permission is back`() {
        media.add("a.jpg")
        media.add("b.jpg")
        update()
        arrives(assetOf(1, "a.jpg"), assetOf(2, "b.jpg"))
        val keys = (0 until 2).map(timeline()::key)
        media.access = MediaAccess(Access.NONE, Access.NONE, locations = false)
        update()
        media.access = MediaAccess(Access.ALL, Access.ALL, locations = true)
        update()

        assertEquals(keys, (0 until 2).map(timeline()::key))
        assertEquals(listOf("a.jpg", "b.jpg"), keys.map { runBlocking { phone.picture(it) }?.name }.sortedBy { it })
    }

    @Test
    fun `an edit is not in the phone's own file, which it is made from`() {
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        learn(file, "a")
        arrives(assetOf(1, "a"))
        val key = keyOf(id(1))
        Changes(database).enqueue(EditChange.Turn(1), longArrayOf(key))
        assertNull(runBlocking { phone.picture(key) })
        assertEquals("a.jpg", runBlocking { phone.unedited(key) }?.name)
    }

    @Test
    fun `finds everything again after the media store was built anew`() {
        val file = media.add("a.jpg", "a".toByteArray())
        media.add("b.jpg", "bb".toByteArray())
        media.add("c.jpg", "ccc".toByteArray())
        update()
        learn(file, "a")
        arrives(assetOf(1, "a"))
        val before = shown().associateWith(::keyOf)
        media.reset()
        media.delete(media.key("c.jpg"))
        media.opened.clear()
        update()

        assertEquals(before - "c.jpg", shown().associateWith(::keyOf))
        assertEquals(emptyList<MediaKey>(), media.opened)
        assertEquals("a.jpg", runBlocking { phone.picture(keyOf(id(1))) }?.name)
    }

    @Test
    fun `the files of a memory card go and come back with it`() {
        media.mounted = listOf(PRIMARY, "1234-5678")
        media.add("a.jpg")
        media.add("card.jpg", volume = "1234-5678")
        update()
        val key = keyOf("card.jpg")
        media.mounted = listOf(PRIMARY)
        update()
        assertEquals(listOf("a.jpg"), shown())

        media.mounted = listOf(PRIMARY, "1234-5678")
        media.opened.clear()
        update()
        assertEquals(key, keyOf("card.jpg"))
        assertEquals(emptyList<MediaKey>(), media.opened)
    }

    @Test
    fun `works without generations, before Android 11`() {
        media.generations = false
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        media.add("b.jpg", "bb".toByteArray())
        clock.millis += 60_000
        media.change(file, "edited".toByteArray(), modifiedSeconds = clock.millis / 1000)
        update()
        assertEquals(setOf("a.jpg", "b.jpg"), shown().toSet())
        val told = revision.value
        update()
        assertEquals(told, revision.value)

        media.delete(file)
        update()
        assertEquals(listOf("b.jpg"), shown())
    }

    @Test
    fun `many files are there at once at the media store's time, then at their own`() {
        repeat(100) { media.add("$it.jpg", "x".repeat(it + 1).toByteArray(), taken = at("2020-01-01T00:00:00") + it) }
        val seen = mutableListOf<Pair<Int, Long>>()
        phone =
            Phone(database, revision, { timeline().let { seen += it.size to it.takenAt(0) } }, clock) {
                ZoneId.of("Europe/Berlin")
            }
        update()

        assertEquals(100 to at("2024-05-01T10:00:00"), seen.first())
        assertEquals(100 to at("2020-01-01T00:00:00") + 99, seen.last())
    }

    @Test
    fun `a file that cannot be read keeps the best guess and is not tried again and again`() {
        arrives(assetOf(1, "x"))
        val broken = media.add("a.jpg", "a".toByteArray())
        media.onOpen = { throw java.io.IOException("broken") }
        update()
        assertEquals(setOf(id(1), "a.jpg"), shown().toSet())
        media.opened.clear()
        update()
        assertEquals(emptyList<MediaKey>(), media.opened)

        media.onOpen = { }
        clock.millis += 60_000
        media.change(broken, "x".toByteArray(), modifiedSeconds = clock.millis / 1000)
        update()
        assertEquals(listOf(id(1)), shown())
    }

    @Test
    fun `hashes of a file that changed since are left aside`() {
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        clock.millis += 60_000
        media.change(file, "b".toByteArray(), modifiedSeconds = clock.millis / 1000)
        update()
        runBlocking { phone.learn(listOf(FileHash(file, 1, clock.millis / 1000 - 60, content("a"), clock.millis))) }
        arrives(assetOf(1, "a"))
        update()

        assertEquals(setOf(id(1), "a.jpg"), shown().toSet())
    }

    @Test
    fun `of a trimmed video the phone's own file is played but never handed out`() {
        val file = media.add("a.mp4", "a".toByteArray(), MediaKind.VIDEO)
        update()
        val entry = keyOf("a.mp4")
        assertEquals(file, runBlocking { phone.toHandOut(entry) }?.media)
        learn(file, "a")

        fun filesOf(trim: String?): List<MediaKey?> {
            val video = listOf(resource(0x1001, "video", sha256 = content("a"), size = 1, durationMs = 10_000))
            arrives(asset(1, kind = "video", durationMs = 10_000, trim = trim, resources = video))
            val key = keyOf(id(1))
            return runBlocking { listOf(phone.toHandOut(key), phone.picture(key), phone.video(key)) }.map { it?.media }
        }
        assertEquals(listOf(file, file, file), filesOf(trim = null))
        assertEquals(listOf(null, file, file), filesOf(trim(1_000, 5_000, state = "pending")))
        val made = trim(1_000, 5_000)
        assertEquals("the server has a picture of the part", listOf(null, null, file), filesOf(made))
    }

    @Test
    fun `an asset's picture is the phone's own only while they are the same`() {
        val file = media.add("a.jpg", "a".toByteArray())
        update()
        val entry = keyOf("a.jpg")
        assertEquals(file, runBlocking { phone.picture(entry) }?.media)
        assertEquals("a.jpg", runBlocking { phone.file(entry).first() }?.name)
        learn(file, "a")
        arrives(assetOf(1, "a"), asset(2))
        assertEquals(file, runBlocking { phone.picture(keyOf(id(1))) }?.media)
        assertNull(runBlocking { phone.file(entry).first() })
        assertNull(runBlocking { phone.picture(keyOf(id(2))) })

        arrives(assetOf(1, "a", "edited elsewhere", roles = listOf("photo", "fullSizePhoto")))
        assertNull(runBlocking { phone.picture(keyOf(id(1))) })
    }

    @Test
    fun `changes to entries that are only on the phone are never queued`() {
        media.add("a.jpg")
        update()
        val changes = Changes(database)

        assertFalse(changes.enqueue(Change.FAVOURITE, longArrayOf(keyOf("a.jpg"))))
        assertNull(changes.next())
    }

    /** Runs [Phone.follow] while [block] runs. */
    private fun following(
        folders: Flow<Set<String>> = flowOf(setOf(CAMERA_FOLDER)),
        looks: Flow<Any?> = flowOf(Unit),
        reads: Flow<Any?> = emptyFlow(),
        read: suspend (Long) -> List<FileHash> = { emptyList() },
        block: suspend () -> Unit,
    ) = runBlocking(Dispatchers.Default) {
        val following = launch { phone.follow(media, folders, looks, reads, read) }
        withTimeout(10.seconds) { block() }
        following.cancel()
    }

    private suspend fun until(vararg names: String) = revision.first { shown().toSet() == names.toSet() }

    @Test
    fun `follows the media store, the folders and what the server brings`() {
        media.add("a.jpg", "a".toByteArray())
        media.add("trip.jpg", "trip".toByteArray(), folder = "Pictures/Trip/")
        val looks = MutableStateFlow(0)
        val chosen = MutableStateFlow(setOf(CAMERA_FOLDER))
        following(chosen, looks) {
            until("a.jpg")
            media.add("b.jpg", "bb".toByteArray())
            looks.value = 1
            until("a.jpg", "b.jpg")
            chosen.value = setOf(CAMERA_FOLDER, "Pictures/Trip/")
            until("a.jpg", "b.jpg", "trip.jpg")

            // Something else of that size: it waits only until the file is read.
            arrives(assetOf(1, "x"))
            revision.update { it + 1 }
            until(id(1), "a.jpg", "b.jpg", "trip.jpg")
        }
    }

    @Test
    fun `reads nothing the backup has read, even before the file is taken in`() {
        val first = media.add("a.jpg", "a".toByteArray())
        arrives(assetOf(1, "a"))
        val modified = media.modifiedSeconds(first)
        val reads = MutableStateFlow(0)
        val asked = CopyOnWriteArrayList<Long>()
        val known = CopyOnWriteArrayList(listOf(FileHash(first, 1, modified, content("a"), 70)))
        val looks = MutableStateFlow(0)
        following(looks = looks, reads = reads, read = { since ->
            asked += since
            known.filter { it.readAtMillis >= since }
        }) {
            until(id(1))
            // Only its time; the content was known.
            withTimeout(5.seconds) { while (media.opened.isEmpty()) delay(10) }
            assertEquals(listOf(first), media.opened)

            val second = media.add("b.jpg", "bb".toByteArray())
            known += FileHash(second, 2, media.modifiedSeconds(second), content("bb"), 80)
            // Asked for what is newer only once it has taken in the one before.
            while (asked.last() < 80) {
                reads.value++
                delay(10)
            }
            looks.value = 1
            until(id(1), "b.jpg")
            val key = keyOf("b.jpg")
            arrives(assetOf(2, "bb"))
            assertEquals(key, keyOf(id(2)))
        }
        assertEquals(listOf(0L, 70L, 80L), asked.distinct())
    }
}
