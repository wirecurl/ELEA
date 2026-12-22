package elea.android.ui.photos

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ImageLoaderTest {
    /** What was asked for, in order, and what is still being worked on. */
    private val asked = ArrayList<String>()
    private val pending = LinkedHashMap<String, CompletableDeferred<String?>>()

    private val source =
        object : ImageSource<String> {
            override suspend fun find(
                key: Long,
                pixels: Int,
            ) = answer("find $key")

            override suspend fun fetch(
                key: Long,
                pixels: Int,
            ) = answer("fetch $key")
        }

    private suspend fun answer(question: String): String? {
        asked += question
        val answer = CompletableDeferred<String?>()
        pending[question] = answer
        try {
            return answer.await()
        } finally {
            pending -= question
        }
    }

    private fun wanted(
        vararg keys: Long,
        version: Int = 1,
        pixels: Int = 100,
    ) = Wanted(keys, IntArray(keys.size) { version }, pixels)

    private fun test(
        limit: Long = 1000,
        block: suspend TestScope.(ImageLoader<String>) -> Unit,
    ) = runTest {
        block(ImageLoader(backgroundScope, source, limit) { it.length })
    }

    private fun TestScope.answer(
        question: String,
        image: String?,
    ) {
        testScheduler.runCurrent()
        checkNotNull(pending[question]) { "$question was not asked, but $asked" }.complete(image)
        testScheduler.runCurrent()
    }

    @Test
    fun `looks on the phone first, then asks the server`() =
        test { loader ->
            loader.want(wanted(1, 2), fetch = true)
            answer("find 1", "one")
            answer("find 2", null)
            answer("fetch 2", "two")
            assertEquals(listOf("one", "two"), listOf(loader[1], loader[2]))
            assertEquals(2, loader.arrivals)

            loader.want(wanted(2, 1), fetch = true)
            testScheduler.runCurrent()
            assertEquals("nothing twice", listOf("find 1", "find 2", "fetch 2"), asked)
        }

    @Test
    fun `asks for the most urgent first, a few at a time`() =
        test { loader ->
            loader.want(wanted(*LongArray(20) { 20L - it }), fetch = true)
            testScheduler.runCurrent()
            assertEquals(listOf("find 20", "find 19", "find 18", "find 17"), asked)
            answer("find 18", null)
            assertEquals(listOf("find 16", "fetch 18"), asked.drop(4).sortedDescending())
        }

    @Test
    fun `asks the server for nothing while told not to`() =
        test { loader ->
            loader.want(wanted(1), fetch = false)
            answer("find 1", null)
            assertTrue(pending.isEmpty())
            loader.want(wanted(1), fetch = true)
            answer("fetch 1", "one")
            assertEquals("one", loader[1])
            assertEquals(listOf("find 1", "fetch 1"), asked)
        }

    @Test
    fun `drops what is no longer wanted`() =
        test { loader ->
            loader.want(wanted(1, 2), fetch = true)
            answer("find 1", null)
            loader.want(wanted(2, 3), fetch = true)
            testScheduler.runCurrent()
            assertEquals(setOf("find 2", "find 3"), pending.keys)
            loader.want(wanted(1), fetch = true)
            answer("fetch 1", "one")
            assertEquals("one", loader[1])
        }

    @Test
    fun `an image in a new version stays until that arrives`() =
        test { loader ->
            loader.want(wanted(1), fetch = true)
            answer("find 1", "old")
            loader.want(wanted(1, version = 2), fetch = true)
            answer("find 1", null)
            assertEquals("old", loader[1])
            answer("fetch 1", "new")
            assertEquals("new", loader[1])
        }

    @Test
    fun `loads an image again when it is needed larger, but not smaller`() =
        test { loader ->
            loader.want(wanted(1, pixels = 100), fetch = true)
            answer("find 1", "small")
            loader.want(wanted(1, pixels = 50), fetch = true)
            testScheduler.runCurrent()
            assertTrue(pending.isEmpty())
            loader.want(wanted(1, pixels = 200), fetch = true)
            answer("find 1", "large")
            assertEquals("large", loader[1])
        }

    @Test
    fun `asks for what could not be had only when told or in a new version`() =
        test { loader ->
            loader.want(wanted(1), fetch = true)
            answer("find 1", null)
            answer("fetch 1", null)
            loader.want(wanted(1), fetch = true)
            testScheduler.runCurrent()
            assertTrue(pending.isEmpty())

            loader.retry()
            answer("fetch 1", null)
            loader.want(wanted(1, version = 2), fetch = true)
            answer("find 1", null)
            answer("fetch 1", "one")
            assertEquals("one", loader[1])
        }

    @Test
    fun `forgets the images not used for longest, never the wanted ones`() =
        test(limit = 10) { loader ->
            loader.want(wanted(1, 2, 3), fetch = true)
            listOf("find 1" to "aaaa", "find 2" to "bbbb", "find 3" to "cccc").forEach { (key, image) ->
                answer(key, image)
            }
            assertEquals(listOf("aaaa", "bbbb", "cccc"), listOf(1L, 2L, 3L).map { loader[it] })

            loader[1]
            loader.want(wanted(4), fetch = true)
            answer("find 4", "dd")
            assertEquals(listOf("aaaa", null, "cccc", "dd"), listOf(1L, 2L, 3L, 4L).map { loader[it] })
        }

    @Test
    fun `a larger image takes the room of the one it replaces`() =
        test(limit = 10) { loader ->
            loader.want(wanted(1), fetch = true)
            answer("find 1", "a".repeat(6))
            loader.want(wanted(2), fetch = true)
            answer("find 2", "b")
            loader.want(wanted(1, pixels = 200), fetch = true)
            answer("find 1", "a".repeat(9))
            assertEquals("b", loader[2])
            loader.want(wanted(3), fetch = true)
            answer("find 3", "c")
            assertEquals(listOf(null, "b", "c"), listOf(1L, 2L, 3L).map { loader[it] })
        }
}
