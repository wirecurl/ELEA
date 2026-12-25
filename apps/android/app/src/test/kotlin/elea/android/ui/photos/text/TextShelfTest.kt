package elea.android.ui.photos.text

import elea.core.ApiException
import elea.store.TextLine
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.IOException

@OptIn(ExperimentalCoroutinesApi::class)
class TextShelfTest {
    private val asked = ArrayList<Reading>()
    private var answer: suspend (Reading) -> List<TextLine> = { listOf(textLine("text ${it.key}")) }
    private val shelf =
        TextShelf {
            asked += it
            answer(it)
        }

    private fun reading(
        key: Long,
        picture: String = "first",
        find: String? = null,
        isOriginal: Boolean = false,
    ) = Reading(key, picture, find, isOriginal)

    private fun List<TextLine>.text() = flatMap { it.words }.joinToString(" ") { it.text }

    @Test
    fun `asks for nothing about photos swiped past`() =
        runTest {
            for (key in 1L..3L) {
                val swiped = launch { shelf.read(reading(key)) }
                advanceTimeBy(TextShelf.LOOK / 2)
                swiped.cancel()
            }
            shelf.read(reading(4))
            assertEquals(listOf(reading(4)), asked)
            assertEquals("text 4", shelf.of(4).text())
            assertNull(shelf[reading(1)])
        }

    @Test
    fun `an answer that comes after a swipe never shows on another photo`() =
        runTest {
            val late = CompletableDeferred<Unit>()
            answer = {
                if (it.key == 1L) late.await()
                listOf(textLine("text ${it.key}"))
            }
            val slow = launch { shelf.read(reading(1)) }
            advanceTimeBy(TextShelf.LOOK * 2)
            slow.cancel()
            launch { shelf.read(reading(2)) }
            advanceUntilIdle()
            late.complete(Unit)
            advanceUntilIdle()
            assertEquals("text 2", shelf.of(2).text())
            assertEquals(emptyList<TextLine>(), shelf.of(1))
        }

    @Test
    fun `what was read is not asked for again, until the picture or the search is another`() =
        runTest {
            repeat(2) { shelf.read(reading(1)) }
            shelf.read(reading(1, picture = "turned"))
            shelf.read(reading(1, picture = "turned", find = "milk"))
            assertEquals(
                listOf(reading(1), reading(1, "turned"), reading(1, "turned", find = "milk")),
                asked,
            )
        }

    @Test
    fun `what cannot be had is not there, and asked for the next time`() =
        runTest {
            val failures =
                listOf(
                    ApiException.Unreachable(IOException()),
                    ApiException.Unexpected(502),
                    ApiException.Refused(500, "internal", emptyList(), null, ""),
                )
            for (failure in failures) {
                answer = { throw failure }
                shelf.read(reading(1))
                assertNull(shelf[reading(1)])
                assertEquals(emptyList<TextLine>(), shelf.of(1))
            }
            answer = { emptyList() }
            shelf.read(reading(1))
            shelf.read(reading(1))
            assertEquals("no text is an answer", failures.size + 1, asked.size)
        }

    @Test
    fun `the text of the original does not stand for that of the photo`() =
        runTest {
            shelf.read(reading(1))
            answer = { listOf(textLine("untouched")) }
            launch { shelf.read(reading(1, isOriginal = true)) }
            runCurrent()
            assertNull(shelf[reading(1, isOriginal = true)])
            advanceUntilIdle()
            assertEquals("untouched", shelf[reading(1, isOriginal = true)]?.text())
            assertEquals("text 1", shelf.of(1).text())
        }

    @Test
    fun `keeps only the photos looked at last`() =
        runTest {
            val many = TextShelf.KEPT + 3L
            for (key in 1..many) shelf.read(reading(key))
            assertEquals(emptyList<TextLine>(), shelf.of(3))
            assertEquals("text 4", shelf.of(4).text())
            assertEquals("text $many", shelf.of(many).text())
        }
}
