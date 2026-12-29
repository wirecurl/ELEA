package elea.core

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class ComparisonTest {
    @Serializable
    private class Cases(
        val arrangements: List<Arranged>,
        val steps: List<Steps>,
    )

    @Serializable
    private class Arranged(
        val name: String,
        val room: List<Int>,
        val aspects: List<Float>,
        val gap: Int,
        val result: Panes,
    )

    @Serializable
    private class Panes(
        val columns: Int,
        val width: Int,
        val height: Int,
    )

    @Serializable
    private class Steps(
        val name: String,
        val photos: List<String>,
        val steps: List<List<String>>,
        val shown: List<String>,
        val out: List<String>? = null,
        val focus: String?,
    )

    private val json = Json { ignoreUnknownKeys = true }
    private val cases =
        json.decodeFromString<Cases>(File("../../../crates/protocol/comparison-cases.json").readText())
    private val five = Comparison.of(listOf(1, 2, 3, 4, 5))
    private val all = five.shown()

    @Test
    fun `arranges photos as the shared cases say`() {
        assertTrue(cases.arrangements.isNotEmpty())
        for (case in cases.arrangements) {
            val (width, height) = case.room
            val expected = case.result.run { Arrangement(columns, this.width, this.height) }
            assertEquals(case.name, expected, Arrangement.of(width, height, case.aspects, case.gap))
        }
    }

    @Test
    fun `takes photos out and puts them back as the shared cases say`() {
        fun keyOf(photo: String) = photo.single().code.toLong()
        assertTrue(cases.steps.isNotEmpty())
        for (case in cases.steps) {
            val gone = HashSet<Long>()
            val end =
                case.steps.fold(Comparison.of(case.photos.map(::keyOf))) { comparison, (step, photo) ->
                    val (shown, key) = comparison.shown(gone) to keyOf(photo)
                    when (step) {
                        "gone" -> comparison.also { gone += key }
                        "takeOut" -> comparison.without(shown, key)
                        "bringBack" -> comparison.with(key, gone, Comparison.MOST)
                        "focus" -> comparison.focusOn(shown, key, Comparison.MOST)
                        else -> error(step)
                    }
                }
            assertEquals(case.name, case.shown.map(::keyOf), end.shown(gone))
            case.out?.let { assertEquals(case.name, it.map(::keyOf), end.out) }
            assertEquals(case.name, case.focus?.let(::keyOf), end.focused(end.shown(gone)))
        }
    }

    @Test
    fun `begins at the photo it was asked for`() {
        assertEquals(1L, five.focused(all))
        val third = Comparison.of(all, from = 3)
        assertEquals(3L, third.focused(all))
        assertEquals(listOf(3L, 4L), third.onScreen(all, room = 2))
        assertEquals("one that is not among them", 1L, Comparison.of(all, from = 9).focused(all))
        assertNull(Comparison.of(emptyList()).focused(emptyList()))
    }

    @Test
    fun `the last ones fill a screen with room for two`() {
        assertEquals(listOf(4L, 5L), Comparison.of(all, from = 5).onScreen(all, room = 2))
        val next = five.turned(all, by = 1, room = 2)
        assertEquals(listOf(3L, 4L), next.onScreen(all, room = 2))
        assertEquals("the first on the screen has the focus", 3L, next.focused(all))
        val last = next.turned(all, by = 1, room = 2)
        assertEquals(listOf(4L, 5L), last.onScreen(all, room = 2))
        assertSame("there is nothing behind them", last, last.turned(all, by = 1, room = 2))
        assertEquals(listOf(2L, 3L), last.turned(all, by = -1, room = 2).onScreen(all, room = 2))
        assertSame(five, five.turned(all, by = -1, room = 2))
        assertSame("all of them are on the screen", five, five.turned(all, by = 1, room = Comparison.MOST))
        assertEquals(emptyList<Long>(), five.turned(emptyList(), by = 1, room = 2).onScreen(emptyList(), room = 2))
    }

    @Test
    fun `turns the screen no further than the focus needs`() {
        assertEquals(listOf(1L, 2L), five.focusOn(all, 2, room = 2).onScreen(all, room = 2))
        val fourth = five.focusOn(all, 4, room = 2)
        assertEquals(listOf(3L, 4L), fourth.onScreen(all, room = 2))
        assertEquals(listOf(2L, 3L), fourth.focusOn(all, 2, room = 2).onScreen(all, room = 2))
    }

    @Test
    fun `the next photo comes up for one that is taken out`() {
        val second = five.without(all, 1)
        assertEquals(listOf(2L, 3L), second.onScreen(second.shown(), room = 2))
        val end = five.focusOn(all, 5, room = 2)
        val left = end.without(all, 5)
        assertEquals("those before fill the screen", listOf(3L, 4L), left.onScreen(left.shown(), room = 2))
        val back = left.with(5, emptySet(), room = 2)
        assertEquals(listOf(4L, 5L), back.onScreen(back.shown(), room = 2))
    }

    @Test
    fun `follows a photo that has another key`() {
        val renamed =
            five
                .focusOn(all, 3, Comparison.MOST)
                .without(all, 2)
                .renamed(mapOf(2L to 20L, 3L to 30L))
        assertEquals(listOf(1L, 30L, 4L, 5L), renamed.shown())
        assertEquals(listOf(20L), renamed.out)
        assertEquals(30L, renamed.focused(renamed.shown()))
        assertEquals("two that are the same now", listOf(1L, 3L, 4L, 5L), five.renamed(mapOf(2L to 1L)).shown())
    }

    @Test
    fun `outlasts the end of the app`() {
        val comparison = Comparison.of(all, from = 2).without(all, 3)
        assertEquals(comparison, Json.decodeFromString<Comparison>(Json.encodeToString(comparison)))
    }

    @Test
    fun `keeps photos of no known shape in the room`() {
        for (aspect in listOf(0f, Float.NaN, -1f)) {
            assertEquals(Arrangement(1, 100, 48), Arrangement.of(100, 100, listOf(aspect, aspect), gap = 4))
        }
        assertEquals(Arrangement(1, 100, 80), Arrangement.of(100, 80, emptyList(), gap = 4))
    }
}
