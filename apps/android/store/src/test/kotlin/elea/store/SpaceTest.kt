package elea.store

import elea.core.ApiException
import elea.media.Access
import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import elea.media.MediaAccess
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.PRIMARY
import elea.media.hashed
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.IOException
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

private const val CARD = "1234-5678"
private const val OLD = "2024-01-10T12:00:00"
private const val RECENT = "2024-04-20T12:00:00"

class SpaceTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val clock = Clock(at("2024-05-01T10:00:00"))
    private val media = FakePhone(clock)
    private val revision = MutableStateFlow(0L)
    private val folders = setOf(CAMERA_FOLDER, "Copies/")
    private val scopes = ArrayList<CoroutineScope>()
    private lateinit var database: Database
    private lateinit var phone: Phone
    private lateinit var space: Space

    /** What the server says it keeps, by content. */
    private val safe = HashSet<String>()

    /** What it was asked for, each time. */
    private val asked = CopyOnWriteArrayList<List<String>>()

    /** Called before the server answers. */
    @Volatile
    private var onConfirm: suspend () -> Unit = {}
    private var numbers = 0

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        phone = Phone(database, revision, { revision.update { it + 1 } }, clock) { ZoneId.of("Europe/Berlin") }
        Mirror(database).apply(parsed(page(libraries = listOf(library()))), sync = 1)
        space = start()
    }

    @After
    fun close() {
        scopes.forEach { it.cancel() }
        database.close()
    }

    /** The app starts, be it after it died. */
    private fun start(): Space {
        scopes.forEach { it.cancel() }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO).also(scopes::add)
        val file = folder.root.resolve("space.json")
        return Space(database, revision, scope, file, clock, { ZoneId.of("Europe/Berlin") }) { hashes ->
            asked += hashes
            onConfirm()
            hashes.filterTo(HashSet()) { it in safe }
        }
    }

    private fun at(text: String) = LocalDateTime.parse(text).toInstant(ZoneOffset.UTC).toEpochMilli()

    private fun content(text: String) = text.byteInputStream().hashed { }.sha256

    /** Puts files with their names as content on the phone and, as one asset, on the server. */
    private fun both(
        vararg names: String,
        taken: String = OLD,
        kind: MediaKind = MediaKind.PHOTO,
        trashedAt: String? = null,
    ): List<MediaKey> {
        server(*names, taken = taken, trashedAt = trashedAt)
        return names.map { media.add(it, taken = at(taken), kind = kind, mimeType = typeOf(it)) }
    }

    private fun server(
        vararg names: String,
        taken: String = OLD,
        trashedAt: String? = null,
    ) {
        val number = ++numbers
        val resources =
            names.mapIndexed { index, name ->
                resource(number + 0x1000 * (index + 1), sha256 = content(name), size = name.length)
            }
        val asset = asset(number, taken = taken, trashedAt = trashedAt, resources = resources)
        Mirror(database).apply(parsed(page(assets = listOf(asset))), sync = 1)
        safe += names.map(::content)
    }

    private fun typeOf(name: String) =
        when (name.substringAfterLast('.')) {
            "dng" -> "image/x-adobe-dng"
            "mov" -> "video/quicktime"
            else -> null
        }

    /** What is offered, as the names of the files that go together. */
    private fun offered(): List<List<String>> = spares().map { spare -> spare.files.map { it.item.name }.sorted() }

    private fun spares(): List<Spare> =
        runBlocking {
            phone.update(media, folders)
            space.spares(media).first().all
        }

    private inline fun <reified T : SpaceState> await(): T =
        runBlocking { withTimeout(10.seconds) { space.state.first { it is T } as T } }

    private fun until(holds: () -> Boolean) =
        runBlocking { withTimeout(10.seconds) { while (!holds()) delay(5.milliseconds) } }

    private fun check(): Unit = space.check(media, spares())

    private fun SpaceState.Asking.names() =
        files.map { file ->
            media
                .items(media.volumes().single { it.name == file.key.volume }, folders)
                .single { it.key == file.key }
                .name
        }

    /** The user says yes to Android's question, which removes the files, or to so many of them. */
    private fun agree(files: Int = Int.MAX_VALUE) {
        val asking = await<SpaceState.Asking>()
        space.shown()
        asking.files.take(files).forEach { media.delete(it.key) }
        space.returned(media)
    }

    private fun refuse() {
        await<SpaceState.Asking>()
        space.shown()
        space.returned(media)
    }

    private fun rules(
        keepDays: Int? = null,
        keepFavourites: Boolean = false,
    ) = space.setRules(SpaceRules(keepDays, keepFavourites))

    @Test
    fun `offers what the server has too, but nothing of the last days`() {
        both("old.jpg")
        both("recent.jpg", taken = RECENT)
        both("limit.jpg", taken = "2024-04-01T12:01:00")
        both("over.jpg", taken = "2024-04-01T11:59:00")
        both("today.jpg", taken = "2024-05-01T09:00:00")
        media.add("only here.jpg", taken = at(OLD))

        assertEquals(listOf(listOf("over.jpg"), listOf("old.jpg")), offered())
        rules(keepDays = 7)
        assertEquals(4, offered().size)
        rules(keepDays = 90)
        assertEquals(1, offered().size)
        rules(keepDays = null)
        assertEquals(5, offered().size)
    }

    @Test
    fun `shows as entries what it offers, the newest first`() {
        both("a.jpg", taken = "2024-01-10T12:00:00")
        both("b.jpg", taken = "2024-01-11T12:00:00")
        both("clip.mp4", taken = "2024-01-12T12:00:00", kind = MediaKind.VIDEO)
        runBlocking { phone.update(media, folders) }

        val spares = runBlocking { space.spares(media).first() }

        val timeline = spares.timeline
        assertEquals(spares.all.map { it.key }, (0 until timeline.size).map(timeline::key))
        assertEquals(Amount(photos = 2, videos = 1, files = 3, bytes = 5 + 5 + 8), total(spares.all))
    }

    @Test
    fun `keeps what the phone's gallery marks as a favourite unless it may go too`() {
        val (loved) = both("loved.jpg", "loved.dng")
        both("other.jpg")
        media.favourites += loved

        assertEquals(listOf(listOf("other.jpg")), offered())
        rules()
        assertEquals(2, offered().size)
    }

    @Test
    fun `offers what belongs together as one or not at all`() {
        both("IMG_1.jpg", "IMG_1.dng")
        both("PXL_2.RAW-01.COVER.jpg")
        both("PXL_2.RAW-02.ORIGINAL.dng")
        both("IMG_3.jpg", "IMG_3.mov")
        // The server never got the RAW of the fourth and the clip of the fifth.
        both("IMG_4.jpg")
        media.add("IMG_4.dng", taken = at(OLD), mimeType = "image/x-adobe-dng")
        both("PXL_5.MP.COVER.jpg")
        media.add("pxl_5.mov", taken = at(OLD), mimeType = "video/quicktime")
        // One name says nothing about files that lie in different folders.
        both("IMG_6.jpg")
        media.add("IMG_6.dng", taken = at(OLD), folder = "Copies/", mimeType = "image/x-adobe-dng")

        assertEquals(
            setOf(
                listOf("IMG_1.dng", "IMG_1.jpg"),
                listOf("PXL_2.RAW-01.COVER.jpg", "PXL_2.RAW-02.ORIGINAL.dng"),
                listOf("IMG_3.jpg", "IMG_3.mov"),
                listOf("IMG_6.jpg"),
            ),
            offered().toSet(),
        )
    }

    @Test
    fun `a RAW taken lately keeps its photo and a copy goes with its original`() {
        both("IMG_1.jpg")
        both("IMG_1.dng", taken = RECENT)
        both("IMG_2.jpg")
        media.add("copy of 2.jpg", "IMG_2.jpg".encodeToByteArray(), folder = "Copies/", taken = at(OLD))

        assertEquals(listOf(listOf("IMG_2.jpg", "copy of 2.jpg")), offered())
        assertEquals(Amount(photos = 1, files = 2, bytes = 18), total(spares()))
    }

    @Test
    fun `offers nothing that is in the trash of the server`() {
        both("a.jpg", trashedAt = "2024-04-01T00:00:00Z")

        assertEquals(emptyList<Any>(), offered())
    }

    @Test
    fun `offers nothing while the app may not see everything as it is`() {
        both("a.jpg")
        assertEquals(1, offered().size)

        media.access = MediaAccess(Access.ALL, Access.ALL, locations = false)
        assertEquals(emptyList<Any>(), offered())
        media.access = MediaAccess(Access.SELECTED, Access.SELECTED, locations = true)
        assertEquals(emptyList<Any>(), offered())
    }

    @Test
    fun `offers nothing of a card that was taken out`() {
        server("a.jpg")
        media.mounted = listOf(PRIMARY, CARD)
        media.add("a.jpg", volume = CARD, taken = at(OLD))
        assertEquals(1, offered().size)

        media.mounted = listOf(PRIMARY)

        assertEquals(emptyList<Any>(), offered())
    }

    @Test
    fun `reads everything again and asks the server again before it asks the user`() {
        both("a.jpg", "a.dng")
        both("b.jpg")
        val shown = spares()
        media.opened.clear()
        val read = CopyOnWriteArrayList<Int>()
        onConfirm = { read += media.opened.toSet().size }

        space.check(media, shown)
        val asking = await<SpaceState.Asking>()

        assertEquals(setOf("a.jpg", "a.dng", "b.jpg"), asking.names().toSet())
        assertEquals(listOf(0, 3), read)
        assertEquals(2, asked.size)
        asked.forEach { assertEquals(setOf(content("a.jpg"), content("a.dng"), content("b.jpg")), it.toSet()) }
    }

    @Test
    fun `tells what was removed, and the timeline shows it as before`() {
        both("a.jpg", "a.dng")
        both("b.mp4", kind = MediaKind.VIDEO)
        media.add("only here.jpg", taken = at(OLD))
        val before = spares().map { it.key }
        val entries = timeline()

        check()
        agree()

        val all = Amount(photos = 1, videos = 1, files = 3, bytes = 15)
        assertEquals(SpaceState.Done(all, all), await<SpaceState.Done>())
        assertEquals(emptyList<Any>(), spares())
        assertEquals(entries, timeline())
        assertTrue(entries.containsAll(before))

        media.add("a.jpg", taken = at(OLD))
        assertEquals(listOf(listOf("a.jpg")), offered())
        assertEquals(entries, timeline())
    }

    private fun timeline(): List<Long> =
        database.scan { readTimeline(it, TimelineView.LIBRARY) }.let { all -> (0 until all.size).map(all::key) }

    @Test
    fun `leaves what has other bytes than it is known by and says so first`() {
        val (raw) = both("a.dng", "a.jpg")
        both("b.jpg")
        val shown = spares()
        media.rot(raw, "A.dng".encodeToByteArray())

        space.check(media, shown)

        val checked = await<SpaceState.Checked>()
        assertEquals(Amount(photos = 1, files = 1, bytes = 5), checked.ready)
        assertEquals(mapOf(Stays.CHANGED to 1), checked.staying)
        space.proceed()
        assertEquals(listOf("b.jpg"), await<SpaceState.Asking>().names())
    }

    @Test
    fun `leaves what was edited, joined by another file, marked as a favourite or cannot be read`() {
        val (edited) = both("edited.jpg")
        both("joined.jpg")
        val (loved) = both("loved.jpg")
        val (locked) = both("locked.jpg")
        val (gone) = both("gone.jpg")
        both("fine.jpg")
        val shown = spares()
        media.change(edited, "EDITED.jpg".encodeToByteArray())
        media.add("joined.dng", mimeType = "image/x-adobe-dng")
        media.favourites += loved
        media.delete(gone)
        media.onOpen = { if (it == locked) throw IOException("locked") }

        space.check(media, shown)

        val checked = await<SpaceState.Checked>()
        assertEquals(mapOf(Stays.CHANGED to 4, Stays.UNREADABLE to 1), checked.staying)
        assertEquals(1, checked.ready.files)
    }

    @Test
    fun `leaves everything of a photo of which the server does not confirm one file`() {
        both("a.jpg", "a.dng")
        safe -= content("a.dng")
        val shown = spares()
        media.opened.clear()

        space.check(media, shown)

        val checked = await<SpaceState.Checked>()
        assertEquals(mapOf(Stays.NOT_SAFE to 1), checked.staying)
        assertEquals(Amount(), checked.ready)
        assertEquals("read for nothing", emptyList<MediaKey>(), media.opened)
    }

    @Test
    fun `leaves what changes or leaves the server after it was checked`() {
        val (edited) = both("edited.jpg")
        both("trashed.jpg")
        val (other) = both("other.jpg")
        both("fine.jpg")
        val shown = spares()
        media.rot(other, "OTHER.jpg".encodeToByteArray())
        space.check(media, shown)
        await<SpaceState.Checked>()

        media.change(edited, modifiedSeconds = 5)
        safe -= content("trashed.jpg")
        space.proceed()

        assertEquals(listOf("fine.jpg"), await<SpaceState.Asking>().names())
        agree()
        val done = await<SpaceState.Done>()
        assertEquals(1, done.removed.files)
        assertEquals(3, done.planned.files)
    }

    @Test
    fun `asks for nothing without the server`() {
        both("a.jpg")
        onConfirm = { throw ApiException.Unreachable(IOException("offline")) }

        check()

        assertEquals(SpaceState.Done(Amount(), Amount(), SpaceProblem.OFFLINE), await<SpaceState.Done>())
    }

    @Test
    fun `asks for nothing when the server is gone after everything was read`() {
        both("a.jpg")
        onConfirm = { if (asked.size == 2) throw ApiException.Unreachable(IOException("offline")) }

        check()

        val done = await<SpaceState.Done>()
        assertEquals(SpaceProblem.OFFLINE, done.problem)
        assertEquals(Amount(), done.removed)
    }

    @Test
    fun `tells a server that cannot confirm from one that fails`() {
        both("a.jpg")
        for ((failure, problem) in listOf(
            ApiException.Unexpected(405) to SpaceProblem.OLD_SERVER,
            ApiException.Refused(404, "not_found", emptyList(), null, "") to SpaceProblem.OLD_SERVER,
            ApiException.Refused(500, "internal", emptyList(), null, "") to SpaceProblem.SERVER,
            ApiException.Refused(507, "originals_unavailable", emptyList(), null, "") to SpaceProblem.SERVER,
            ApiException.Unexpected(200) to SpaceProblem.SERVER,
        )) {
            onConfirm = { throw failure }
            check()
            assertEquals(problem, await<SpaceState.Done>().problem)
            space.dismiss()
            await<SpaceState.Idle>()
        }
    }

    @Test
    fun `stops when the app may no longer see everything`() {
        both("a.jpg")
        val shown = spares()
        media.access = MediaAccess(Access.ALL, Access.ALL, locations = false)

        space.check(media, shown)

        assertEquals(SpaceProblem.ACCESS, await<SpaceState.Done>().problem)
        assertTrue(asked.isEmpty())
    }

    @Test
    fun `says that nothing went when the user refuses, and what went when Android removes only some`() {
        both("a.jpg", "a.dng")
        both("b.jpg")
        check()
        refuse()
        assertEquals(Amount(), await<SpaceState.Done>().removed)

        space.dismiss()
        await<SpaceState.Idle>()
        check()
        agree(files = 1)

        val done = await<SpaceState.Done>()
        assertEquals(1, done.removed.files)
        assertEquals(3, done.planned.files)
        assertEquals(5, done.removed.bytes)
    }

    @Test
    fun `asks for more than Android takes at once one after the other until the user refuses`() {
        repeat(2_001) { media.add("$it.jpg", taken = at(OLD)) }
        val assets =
            (0..2_000).map { number ->
                val name = "$number.jpg"
                safe += content(name)
                asset(
                    number,
                    taken = OLD,
                    resources = listOf(resource(number + 0x10000, sha256 = content(name), size = name.length)),
                )
            }
        Mirror(database).apply(parsed(page(assets = assets)), sync = 1)
        check()
        assertEquals(2_000, await<SpaceState.Asking>().files.size)
        assertTrue(asked.all { it.size <= 200 })

        agree()
        runBlocking { withTimeout(10.seconds) { space.state.first { (it as? SpaceState.Asking)?.files?.size == 1 } } }
        refuse()

        val done = await<SpaceState.Done>()
        assertEquals(2_000, done.removed.photos)
        assertEquals(2_001, done.planned.photos)
    }

    @Test
    fun `a question that is not on the screen yet is not taken as answered`() {
        both("a.jpg")
        check()
        await<SpaceState.Asking>()

        space.returned(media)
        space.setRules(SpaceRules(keepDays = 90))
        until { "90" in folder.root.resolve("space.json").readText() }

        assertTrue(space.state.value is SpaceState.Asking)
    }

    @Test
    fun `after the app died it tells what became of the question`() {
        both("a.jpg", "a.dng")
        both("b.jpg")
        check()
        val question = await<SpaceState.Asking>()
        space.shown()
        space = start()
        assertEquals(SpaceState.Idle, space.state.value)
        question.files.forEach { media.delete(it.key) }

        space.returned(media)

        val all = Amount(photos = 2, files = 3, bytes = 15)
        assertEquals(SpaceState.Done(all, all), await<SpaceState.Done>())
        // It died again before anyone read it.
        space = start()
        assertEquals(SpaceState.Done(all, all), space.state.value)
        space.dismiss()
        await<SpaceState.Idle>()
        space = start()
        assertEquals(SpaceState.Idle, space.state.value)
    }

    @Test
    fun `does not take files for removed that it only cannot see`() {
        server("a.jpg")
        media.mounted = listOf(PRIMARY, CARD)
        val key = media.add("a.jpg", volume = CARD, taken = at(OLD))
        both("b.jpg")
        check()
        await<SpaceState.Asking>()
        space = start()

        media.access = MediaAccess(Access.NONE, Access.NONE, locations = false)
        space.returned(media)
        media.access = MediaAccess(Access.ALL, Access.ALL, locations = true)
        media.mounted = listOf(PRIMARY)
        space.returned(media)

        val done = await<SpaceState.Done>()
        assertEquals("$key is on the card", Amount(), done.removed)
        assertEquals(2, done.planned.files)
    }

    @Test
    fun `knows files again after the media store gave its ids anew`() {
        both("a.jpg")
        val (gone) = both("b.jpg")
        check()
        await<SpaceState.Asking>()
        space.shown()
        media.delete(gone)
        media.reset()

        space.returned(media)

        assertEquals(Amount(photos = 1, files = 1, bytes = 5), await<SpaceState.Done>().removed)
    }

    @Test
    fun `stops reading when the user has enough`() {
        both("a.jpg")
        val reached = CompletableDeferred<Unit>()
        onConfirm = {
            reached.complete(Unit)
            CompletableDeferred<Unit>().await()
        }
        check()
        runBlocking { withTimeout(10.seconds) { reached.await() } }
        assertTrue(space.state.value is SpaceState.Checking)

        space.cancel()

        await<SpaceState.Idle>()
        onConfirm = {}
        check()
        await<SpaceState.Asking>()
    }

    @Test
    fun `keeps the rules, and starts anew from a file nobody can read`() {
        rules(keepDays = 7)
        val file = folder.root.resolve("space.json")
        until { file.exists() }
        assertEquals(SpaceRules(7, keepFavourites = false), start().rules.value)

        file.writeText("{")
        assertEquals(SpaceRules(), start().rules.value)
        assertFalse(start().state.value is SpaceState.Done)
    }

    @Test
    fun `parts what has marks in common, also by way of others`() {
        val parts = listOf("ab", "cd", "bc", "e", "xe", "f").together { it.toList() }

        assertEquals(listOf(listOf("ab", "cd", "bc"), listOf("e", "xe"), listOf("f")), parts)
    }
}
