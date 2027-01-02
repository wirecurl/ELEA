package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import androidx.compose.runtime.BroadcastFrameClock
import elea.core.Gradient
import elea.core.Mask
import elea.core.PhotoSize
import elea.core.Place
import elea.core.Subject
import elea.core.SubjectKind
import elea.engine.Cells
import elea.engine.Colour
import elea.engine.LookTable
import elea.engine.PhotoDraft
import elea.engine.Setting
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

private const val MAP = "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a"

@OptIn(ExperimentalCoroutinesApi::class)
class DarkroomTest {
    /** One without pixels: tests have none of Android, whose own way to make one fails there. */
    private val picture =
        Class.forName("sun.misc.Unsafe").run {
            val unsafe = getDeclaredField("theUnsafe").apply { isAccessible = true }.get(null)
            getMethod("allocateInstance", Class::class.java).invoke(unsafe, Bitmap::class.java) as Bitmap
        }

    private data class Drawn(
        val exposure: Double,
        val isExact: Boolean = false,
    ) : Shown {
        override fun drawOn(
            canvas: Canvas,
            matrix: Matrix,
            size: PhotoSize,
            scale: Float,
        ) = Unit
    }

    private data class Masked(
        val masks: List<Mask>,
        val subjects: List<FoundSubject> = emptyList(),
    ) : Shown {
        override fun drawOn(
            canvas: Canvas,
            matrix: Matrix,
            size: PhotoSize,
            scale: Float,
        ) = Unit
    }

    private inner class Fake : Developer {
        val made = mutableListOf<Drawn>()
        val areas = mutableListOf<Pair<Mask, FoundSubject?>>()
        var prepared = 0
        var isClosed = false
        var hasRoom = true

        override fun prepareDetail() {
            prepared += 1
        }

        override fun prepareTints(): Boolean = hasRoom

        override fun develop(
            recipe: Recipe,
            table: LookTable?,
            subjects: List<FoundSubject>,
            isExact: Boolean,
        ): Shown? {
            val (colour, masks) = recipe
            if (masks.isNotEmpty()) return Masked(masks, subjects)
            val drawn = Drawn(colour[Setting.EXPOSURE], isExact)
            made += drawn
            val lacksTable = LookTable.neededBy(colour.adjustments) != table?.sha256
            return drawn.takeIf { it.exposure < 5 && !lacksTable }
        }

        override fun draw(
            area: MaskArea,
            subject: FoundSubject?,
        ): Bitmap {
            areas += area.mask to subject
            return picture
        }

        override fun close() {
            isClosed = true
        }
    }

    private val plain = Drawn(0.0)

    /** What the phone has of the tables of looks, and what the server has. */
    private val here = mutableMapOf<String, ByteArray>()
    private val there = mutableMapOf<String, ByteArray>()
    private val developer = Fake()
    private var opened = 0
    private val frames = BroadcastFrameClock()
    private val colours = MutableStateFlow(Colour.PLAIN)

    private suspend fun find(
        sha256: String,
        fetch: Boolean,
    ): ByteArray? {
        if (fetch) {
            delay(1000)
            there[sha256]?.let { here[sha256] = it }
        }
        return here[sha256]
    }

    /** The same for the subjects of masks. */
    private val subjectsHere = mutableMapOf<String, FoundSubject>()
    private val subjectsThere = mutableMapOf<String, FoundSubject>()
    private var fetches = 0

    private suspend fun findSubject(
        name: String,
        fetch: Boolean,
    ): FoundSubject? {
        if (fetch) {
            delay(1000)
            fetches += 1
            subjectsThere[name]?.let { subjectsHere[name] = it }
        }
        return subjectsHere[name]
    }

    private fun exposure(stops: Double) = Colour.PLAIN.with(Setting.EXPOSURE, stops)

    private fun TestScope.darkroom(): Darkroom {
        val room =
            Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
        val open = {
            opened += 1
            developer
        }
        backgroundScope.launch(frames) { room.develop(plain, open, colours.map(::Recipe)) }
        runCurrent()
        return room
    }

    private fun TestScope.frame() {
        frames.sendFrame(0)
        runCurrent()
    }

    @Test
    fun `a photo without light and colour is shown as it is, at no cost`() =
        runTest {
            val room = darkroom()
            assertSame(plain, room.shown)
            advanceTimeBy(1000)
            assertNull(room.lacking)
            assertEquals(0, opened)
        }

    @Test
    fun `what detail needs is there before the first change once it is expected`() =
        runTest {
            val room = darkroom()
            assertEquals(0, developer.prepared)
            room.expectDetail()
            room.expectDetail()
            runCurrent()
            assertEquals(1, developer.prepared)
            assertSame(plain, room.shown)
            assertEquals(emptyList<Drawn>(), developer.made)
        }

    @Test
    fun `it follows the finger roughly, frame by frame, and is exact once that rests`() =
        runTest {
            colours.value = exposure(0.5)
            val room = darkroom()
            assertEquals(Drawn(0.5), room.shown)
            listOf(1.0, 1.5, 2.0).forEach {
                colours.value = exposure(it)
                runCurrent()
            }
            assertEquals("the screen has yet to show the last one", listOf(Drawn(0.5)), developer.made)
            frame()
            assertEquals("those between are left out", Drawn(2.0), room.shown)
            assertEquals(2, developer.made.size)
            advanceTimeBy(140)
            assertEquals(Drawn(2.0), room.shown)
            advanceTimeBy(20)
            assertEquals(Drawn(2.0, isExact = true), room.shown)

            frame()
            colours.value = Colour.PLAIN
            runCurrent()
            assertSame(plain, room.shown)
            assertEquals(1, opened)
        }

    @Test
    fun `with more of the photo it is exact once more`() =
        runTest {
            val pixels = MutableStateFlow(0)
            colours.value = exposure(1.0)
            val room = Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
            backgroundScope.launch(frames) { room.develop(plain, { developer }, colours.map(::Recipe), pixels) }
            advanceTimeBy(200)
            assertEquals(1, developer.made.count { it.isExact })
            pixels.value = 1
            advanceTimeBy(200)
            assertEquals(Drawn(1.0, isExact = true), room.shown)
            assertEquals(2, developer.made.count { it.isExact })
        }

    @Test
    fun `it tells whether there is memory for the colours of masks`() =
        runTest {
            for (hasRoom in listOf(true, false)) {
                developer.hasRoom = hasRoom
                val room = darkroom()
                val answer = async { room.canTint() }
                advanceTimeBy(200)
                assertEquals(hasRoom, answer.await())
                assertSame("the photo is there either way", plain, room.shown)
            }
        }

    @Test
    fun `an exact one that comes too late is not shown`() =
        runTest {
            colours.value = exposure(1.0)
            val slow =
                object : Developer by developer {
                    override fun develop(
                        recipe: Recipe,
                        table: LookTable?,
                        subjects: List<FoundSubject>,
                        isExact: Boolean,
                    ): Shown? {
                        // The finger moves on while it is drawn.
                        if (isExact && recipe.colour == exposure(1.0)) {
                            colours.value = exposure(3.0)
                            runCurrent()
                        }
                        return developer.develop(recipe, table, subjects, isExact)
                    }
                }
            val room = Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
            backgroundScope.launch(frames) { room.develop(plain, { slow }, colours.map(::Recipe)) }
            runCurrent()
            frame()
            advanceTimeBy(160)
            assertEquals(Drawn(3.0), room.shown)
        }

    @Test
    fun `what cannot be drawn is shown plain, and said`() =
        runTest {
            val room = darkroom()
            colours.value = exposure(5.0)
            frame()
            assertSame(plain, room.shown)
            assertEquals(Lack.LOOK, room.lacking)
            colours.value = exposure(4.0)
            frame()
            assertNull(room.lacking)
        }

    @Test
    fun `the table of an imported look comes from the server once the finger rests, and until then the rest shows`() =
        runTest {
            val sha256 = "ab".repeat(32)
            there[sha256] = table()
            val look = """{"look":{"name":"Swap","lut":"$sha256","strength":100.0},"exposure":%s}"""
            colours.value = Colour.of("""{"adjustments":${look.format("1.0")}}""")
            val room = darkroom()
            assertEquals(Drawn(1.0), room.shown)
            assertEquals(Lack.LOOK, room.lacking)
            advanceTimeBy(1100)
            assertEquals(Lack.LOOK, room.lacking)
            advanceTimeBy(100)
            assertEquals(Drawn(1.0, isExact = true), room.shown)
            assertNull(room.lacking)

            frame()
            colours.value = Colour.of("""{"adjustments":${look.format("2.0")}}""")
            runCurrent()
            assertEquals("now the phone has it", Drawn(2.0) to null, room.shown to room.lacking)
        }

    /** Of a look that changes nothing. */
    private fun table(): ByteArray {
        val corners = (0..7).flatMap { listOf(it and 1, it shr 1 and 1, it shr 2 and 1) }
        val numbers = listOf(0, 0, 0, 1, 1, 1) + corners
        val bytes = ByteBuffer.allocate(12 + numbers.size * 4).order(ByteOrder.LITTLE_ENDIAN)
        bytes.put("ELUT".toByteArray()).putInt(3).putInt(2)
        numbers.forEach { bytes.putFloat(it.toFloat()) }
        return bytes.array()
    }

    @Test
    fun `a photo without light and colour of its own is drawn where a mask gives it some`() =
        runTest {
            val mask = Mask(Gradient(Place(0.5, 0.1), Place(0.5, 0.4)), adjustments = mapOf("exposure" to 1.0))
            val still = Step(PhotoDraft(PhotoSize(400, 300)), masks = listOf(mask.copy(adjustments = emptyMap())))
            assertTrue("one that changes nothing yet is not worth it", still.recipe.isPlain)
            val room = Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
            val step = still.copy(masks = still.masks + mask)
            backgroundScope.launch(frames) { room.develop(plain, { developer }, flowOf(step.recipe)) }
            runCurrent()
            assertEquals(Masked(listOf(mask)), room.shown)
        }

    private val ofSubject = Mask(subject = Subject(MAP), adjustments = mapOf("exposure" to 1.0))
    private val found = FoundSubject(MAP, ByteArray(0), Cells(1, ByteArray(1)))

    @Test
    fun `masks of a subject wait for its map, and are asked for only once`() =
        runTest {
            subjectsThere[MAP] = found
            val recipes = MutableStateFlow(Recipe(exposure(1.0)))
            val room = Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
            backgroundScope.launch(frames) { room.develop(plain, { developer }, recipes) }
            runCurrent()
            frame()
            recipes.value = Recipe(exposure(1.0), listOf(ofSubject))
            runCurrent()
            assertEquals("what was there stays meanwhile", Drawn(1.0) to null, room.shown to room.lacking)
            advanceTimeBy(1200)
            assertEquals(Masked(listOf(ofSubject), listOf(found)), room.shown)
            assertEquals(listOf(found), room.subjects.toList())
            subjectsHere.clear()
            val darker = ofSubject.copy(adjustments = mapOf("exposure" to -1.0))
            recipes.value = Recipe(masks = listOf(darker))
            frame()
            assertEquals("no longer looked for", Masked(listOf(darker), listOf(found)), room.shown)
            assertNull(room.lacking)
        }

    @Test
    fun `without the map of the subject nothing of the recipe shows, and that is said`() =
        runTest {
            val recipes = MutableStateFlow(Recipe(exposure(2.0), listOf(ofSubject)))
            val room = Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
            backgroundScope.launch(frames) { room.develop(plain, { developer }, recipes) }
            advanceTimeBy(1200)
            assertEquals(plain to Lack.SUBJECT, room.shown to room.lacking)
            assertEquals(emptyList<Drawn>(), developer.made)
            recipes.value = Recipe(exposure(2.0))
            frame()
            assertEquals(Drawn(2.0) to null, room.shown to room.lacking)
        }

    @Test
    fun `masks of two subjects wait for both, which are kept for the next ones`() =
        runTest {
            val sky = FoundSubject("0b".repeat(32), ByteArray(0), Cells(1, ByteArray(1)))
            val ofSky = Mask(subject = Subject(sky.name, SubjectKind.SKY), adjustments = mapOf("exposure" to -1.0))
            subjectsThere[MAP] = found
            val recipes = MutableStateFlow(Recipe(masks = listOf(ofSubject, ofSky)))
            val room = Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
            backgroundScope.launch(frames) { room.develop(plain, { developer }, recipes) }
            advanceTimeBy(2200)
            assertEquals("one is not enough", plain to Lack.SUBJECT, room.shown to room.lacking)
            subjectsThere[sky.name] = sky
            recipes.value = Recipe(exposure(1.0), listOf(ofSubject, ofSky))
            repeat(2) {
                advanceTimeBy(1200)
                frame()
            }
            assertEquals(Masked(listOf(ofSubject, ofSky), listOf(found, sky)) to null, room.shown to room.lacking)
            subjectsHere.clear()
            recipes.value = Recipe(masks = listOf(ofSky))
            frame()
            assertEquals("the other one does not bother it", Masked(listOf(ofSky), listOf(sky)), room.shown)
            assertEquals(setOf(found, sky), room.subjects.toSet())
            assertEquals("the first one once, the second once it was there", 3, fetches)
        }

    private fun areaOf(mask: Mask) = MaskArea(mask, shape = 0, stroke = null, room = 1)

    private fun TestScope.darkroom(
        recipe: Recipe,
        areas: Flow<MaskArea?>,
    ): Darkroom {
        val room = Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
        backgroundScope.launch(frames) { room.develop(plain, { developer }, flowOf(recipe), areas = areas) }
        runCurrent()
        return room
    }

    @Test
    fun `where a mask of a subject is shows once its map is there, though it changes nothing yet`() =
        runTest {
            subjectsThere[MAP] = found
            val still = ofSubject.copy(adjustments = emptyMap())
            val other = Mask(Gradient(Place(0.5, 0.1), Place(0.5, 0.4)))
            val areas = MutableStateFlow<MaskArea?>(areaOf(still))
            val room = darkroom(Recipe(exposure(1.0)), areas)
            assertNull(room.area)
            areas.value = areaOf(other)
            frame()
            assertEquals("another one does not wait for it", listOf(other to null), developer.areas)
            assertSame(picture, room.area)
            areas.value = areaOf(still)
            frame()
            assertNull("nor does it show in place of this one", room.area)
            repeat(2) {
                advanceTimeBy(1100)
                frame()
            }
            assertEquals(still to found, developer.areas.last())
            assertSame(picture, room.area)
        }

    @Test
    fun `where a mask is cannot be shown without the map, which takes nothing from the photo`() =
        runTest {
            val areas = MutableStateFlow<MaskArea?>(areaOf(ofSubject.copy(adjustments = emptyMap())))
            val room = darkroom(Recipe(exposure(1.0)), areas)
            assertNull("nobody knows yet", room.lackingOfArea)
            advanceTimeBy(1100)
            assertEquals(Lack.AREA, room.lackingOfArea)
            assertEquals(Drawn(1.0, isExact = true) to null, room.shown to room.lacking)
            areas.value = null
            frame()
            assertNull("nobody asks for it", room.lackingOfArea)
            assertNull(room.area)
            assertEquals(emptyList<Any>(), developer.areas)
        }

    @Test
    fun `a map that comes only for the area serves the photo, too`() =
        runTest {
            val areas = MutableStateFlow<MaskArea?>(null)
            val room = darkroom(Recipe(masks = listOf(ofSubject)), areas)
            advanceTimeBy(1200)
            assertEquals(plain to Lack.SUBJECT, room.shown to room.lacking)
            areas.value = areaOf(ofSubject)
            frame()
            assertNull("the photo says it", room.lackingOfArea)
            advanceTimeBy(900)
            subjectsThere[MAP] = found
            repeat(2) {
                advanceTimeBy(200)
                frame()
            }
            assertSame(picture, room.area)
            assertEquals(Masked(listOf(ofSubject), listOf(found)) to null, room.shown to room.lacking)
        }

    @Test
    fun `the photo and the area ask for the map together`() =
        runTest {
            subjectsThere[MAP] = found
            val room = darkroom(Recipe(masks = listOf(ofSubject)), flowOf(areaOf(ofSubject)))
            repeat(3) {
                advanceTimeBy(1000)
                frame()
            }
            assertEquals(Masked(listOf(ofSubject), listOf(found)), room.shown)
            assertSame(picture, room.area)
            assertEquals(1, fetches)
        }

    @Test
    fun `another photo is shown as soon as it is developed, and until then the one before`() =
        runTest {
            val other = Drawn(-1.0)
            val developed = CompletableDeferred<Unit>()
            val later = Fake()
            val photos = MutableStateFlow(plain)
            colours.value = exposure(1.0)
            val room =
                Darkroom(
                    { _, _ ->
                        developed.await()
                        null
                    },
                    ::findSubject,
                    StandardTestDispatcher(testScheduler),
                )
            backgroundScope.launch(frames) {
                photos.collectLatest { photo ->
                    room.develop(photo, { if (photo == plain) developer else later }, colours.map(::Recipe))
                }
            }
            runCurrent()
            val before = room.shown
            assertEquals(Drawn(1.0), before)

            // Its look has yet to be found.
            colours.value =
                Colour.of(
                    """{"adjustments":{"look":{"name":"Swap","lut":"${"ab".repeat(32)}","strength":100.0},"exposure":2.0}}""",
                )
            photos.value = other
            runCurrent()
            assertTrue(developer.isClosed)
            assertSame(other, room.plain)
            assertSame(before, room.shown)
            developed.complete(Unit)
            runCurrent()
            assertEquals(Drawn(2.0), room.shown)
            assertFalse(later.isClosed)
        }

    @Test
    fun `nothing is left open`() =
        runTest {
            val room = Darkroom(::find, ::findSubject, StandardTestDispatcher(testScheduler))
            assertNull(room.shown)
            colours.value = exposure(1.0)
            val work = backgroundScope.launch(frames) { room.develop(plain, { developer }, colours.map(::Recipe)) }
            runCurrent()
            assertFalse(developer.isClosed)
            work.cancel()
            runCurrent()
            assertTrue(developer.isClosed)
        }

    @Test
    fun `the shader changes light by its place with the numbers of the server`() {
        val constant = Regex("""const (?:float )?([A-Z_]+)(?:: f(?:32|64))? = (-?[0-9.]+);""")

        fun constants(path: String) =
            constant.findAll(File(path).readText()).associate { it.groupValues[1] to it.groupValues[2].toFloat() }
        val shader = constants("src/main/res/raw/develop.agsl")
        val server =
            listOf("color/src/even", "color/src/grid", "color/src/detail", "color/src/local", "color/src/brightness")
                .plus("color/src/subject")
                .plus("protocol/src/adjustments")
                .map { constants("../../../crates/$it.rs") }
                .reduce { all, more ->
                    val twice = all.keys intersect more.keys intersect shader.keys
                    assertEquals("a name for two numbers", emptySet<String>(), twice)
                    all + more
                }
        assertEquals(23, shader.size)
        assertEquals(server.filterKeys { it in shader }, shader)
    }
}
