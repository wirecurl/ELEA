package elea.android.ui.photos.edit

import android.graphics.Canvas
import android.graphics.Matrix
import androidx.compose.runtime.BroadcastFrameClock
import elea.engine.Colour
import elea.engine.Setting
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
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

@OptIn(ExperimentalCoroutinesApi::class)
class DarkroomTest {
    private data class Drawn(
        val exposure: Double,
        val isExact: Boolean = false,
    ) : Shown {
        override val width = 3
        override val height = 2

        override fun drawOn(
            canvas: Canvas,
            matrix: Matrix,
        ) = Unit
    }

    private class Fake : Developer {
        val made = mutableListOf<Drawn>()
        var isClosed = false

        override fun develop(
            colour: Colour,
            isExact: Boolean,
        ): Shown? {
            val drawn = Drawn(colour[Setting.EXPOSURE], isExact)
            made += drawn
            return drawn.takeIf { it.exposure < 5 }
        }

        override fun close() {
            isClosed = true
        }
    }

    private val plain = Drawn(0.0)
    private val developer = Fake()
    private var opened = 0
    private val frames = BroadcastFrameClock()
    private val colours = MutableStateFlow(Colour.PLAIN)

    private fun exposure(stops: Double) = Colour.PLAIN.with(Setting.EXPOSURE, stops)

    private fun TestScope.darkroom(): Darkroom {
        val room =
            Darkroom(plain, StandardTestDispatcher(testScheduler)) {
                opened += 1
                developer
            }
        backgroundScope.launch(frames) { room.develop(colours) }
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
            assertFalse(room.isLacking)
            assertEquals(0, opened)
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
    fun `an exact one that comes too late is not shown`() =
        runTest {
            colours.value = exposure(1.0)
            val slow =
                object : Developer by developer {
                    override fun develop(
                        colour: Colour,
                        isExact: Boolean,
                    ): Shown? {
                        // The finger moves on while it is drawn.
                        if (isExact && colour == exposure(1.0)) {
                            colours.value = exposure(3.0)
                            runCurrent()
                        }
                        return developer.develop(colour, isExact)
                    }
                }
            val room = Darkroom(plain, StandardTestDispatcher(testScheduler)) { slow }
            backgroundScope.launch(frames) { room.develop(colours) }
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
            assertTrue(room.isLacking)
            colours.value = exposure(4.0)
            frame()
            assertFalse(room.isLacking)
        }

    @Test
    fun `nothing is left open`() =
        runTest {
            val room = Darkroom(plain, StandardTestDispatcher(testScheduler)) { developer }
            assertNull(room.shown)
            colours.value = exposure(1.0)
            val work = backgroundScope.launch(frames) { room.develop(colours) }
            runCurrent()
            assertFalse(developer.isClosed)
            work.cancel()
            runCurrent()
            assertTrue(developer.isClosed)
        }

    @Test
    fun `the shader evens out light with the numbers of the server`() {
        val constant = Regex("""const (?:float )?([A-Z]+)(?:: f32)? = (-?[0-9.]+);""")

        fun constants(path: String) =
            constant.findAll(File(path).readText()).associate { it.groupValues[1] to it.groupValues[2].toFloat() }
        val server = constants("../../../crates/color/src/even.rs")
        val shader = constants("src/main/res/raw/develop.agsl")
        assertEquals(8, shader.size)
        assertEquals(server.filterKeys { it in shader }, shader)
    }
}
