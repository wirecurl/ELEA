package elea.android.ui.photos.copies

import elea.android.R
import elea.android.ui.photos.Handed
import elea.android.ui.photos.daily
import elea.android.ui.photos.timelineOf
import elea.core.ApiException
import elea.core.PhotoEdit
import elea.store.CopyItem
import elea.store.CopyOrder
import elea.store.CopyProgress
import elea.store.CopyWish
import elea.store.LastCopies
import elea.store.NoRoom
import elea.store.PhotoState
import elea.store.SavedFile
import elea.store.Timeline
import elea.store.itemsOf
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.job
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import kotlin.time.Duration.Companion.minutes

private val small = CopyWish(2048, keepsPlace = false, text = null)
private val full = CopyWish(null, keepsPlace = true, text = "Anna")

@OptIn(ExperimentalCoroutinesApi::class)
class CopyingTest {
    @get:Rule
    val folder = TemporaryFolder()

    /** A server that makes one copy with every question. */
    private inner class Server : CopySource {
        var last = LastCopies()
        val ordered = mutableListOf<CopyWish>()
        val forgotten = mutableListOf<String>()
        val saved = mutableListOf<CopyItem>()
        var order: suspend (
            List<Long>,
        ) -> CopyOrder? = { keys -> CopyOrder("c${ordered.size}", keys.associateWith { "$it" }) }
        var made = 0
        var failed = emptySet<CopyItem>()
        var progress: suspend (CopyOrder) -> CopyProgress = {
            made += 1
            val total = ordered.last().itemsOf(it.assets.keys.toList()).size
            CopyProgress(total, minOf(made, total - failed.size), failed)
        }
        var save: suspend (CopyItem, File) -> SavedFile? = { (key, version), directory ->
            val text = "copy $key" + version?.let { " as $it" }.orEmpty()
            SavedFile(directory.resolve("IMG.jpg").apply { writeText(text) }, "image/jpeg")
        }

        override suspend fun order(
            keys: List<Long>,
            wish: CopyWish,
        ): CopyOrder? {
            ordered += wish
            return order(keys)
        }

        override suspend fun progress(order: CopyOrder) = progress.invoke(order)

        override suspend fun save(
            order: CopyOrder,
            item: CopyItem,
            directory: File,
            onBytes: (Long) -> Unit,
        ) = save(item, directory).also {
            saved += item
            onBytes(10)
        }

        override fun forget(order: CopyOrder) {
            forgotten += order.id
        }

        override suspend fun last() = last

        override suspend fun remember(last: LastCopies) {
            this.last = last
        }
    }

    private val server = Server()

    private fun test(block: suspend TestScope.(Copying) -> Unit) =
        runTest {
            val copying = Copying(this, server, folder.root, testScheduler.timeSource)
            block(copying)
            copying.dismiss()
            coroutineContext.job.children.forEach { it.join() }
        }

    private suspend inline fun <reified T : Copying.State> Copying.reach(): T {
        while (true) {
            (state as? T)?.let { return it }
            delay(1)
        }
    }

    private suspend fun Copying.ask(count: Int = 2): Copying.State.Asking {
        ask(CopySubject(List(count) { it + 1L }, videos = 0, livePhotos = 0))
        return reach()
    }

    private suspend fun Copying.start(
        wish: CopyWish = small,
        count: Int = 2,
    ) {
        ask(count)
        order(wish)
    }

    private fun refused(
        code: String,
        status: Int = 404,
    ) = ApiException.Refused(status, code, emptyList(), null, "no")

    private fun unreachable() = ApiException.Unreachable(IOException())

    private fun leftovers() =
        folder.root
            .listFiles()
            .orEmpty()
            .size

    @Test
    fun `asks, has the copies made, gets them and keeps none on the server`() =
        test { copying ->
            val asking = copying.ask()
            assertEquals(LastCopies(), asking.last)
            copying.order(small)
            val making = copying.reach<Copying.State.Making>()
            assertEquals(2, making.total)
            val ready = copying.reach<Copying.State.Ready>()
            assertEquals(2, making.done)
            assertEquals(0, ready.failed)
            val files = ready.files.map { it as Handed.Saved }
            assertEquals(listOf("copy 1", "copy 2"), files.map { it.file.readText() })
            assertEquals("each has a place of its own", 2, files.map { it.file }.distinct().size)
            assertEquals(listOf("c1"), server.forgotten)

            copying.handedOver()
            assertNull(copying.state)
            assertTrue("the other app may still read them", files.all { it.file.exists() })
        }

    @Test
    fun `suggests size and text of the last time`() =
        test { copying ->
            copying.start(full)
            copying.reach<Copying.State.Ready>()
            assertEquals(LastCopies(null, "Anna"), copying.ask().last)
            assertNull("but nothing of the place", copying.reach<Copying.State.Asking>().wish)
            copying.order(small)
            copying.reach<Copying.State.Ready>()
            assertEquals("a text that was not wanted this time stays", LastCopies(2048, "Anna"), copying.ask().last)
        }

    @Test
    fun `orders once, however often somebody taps, and says in the question what the server refuses`() =
        test { copying ->
            val answer = CompletableDeferred<CopyOrder?>()
            server.order = { answer.await() }
            val asking = copying.ask()
            copying.order(full)
            copying.order(full)
            while (server.ordered.isEmpty()) delay(1)
            assertTrue(asking.isOrdering)
            answer.completeExceptionally(refused("text_not_drawable", 400))
            while (asking.isOrdering) delay(1)
            assertEquals(1, server.ordered.size)
            assertEquals(Copying.Problem.TEXT_NOT_DRAWN, asking.problem)

            val failures =
                mapOf(
                    refused("insufficient_storage", 507) to Copying.Problem.SERVER_FULL,
                    refused("originals_unavailable", 507) to Copying.Problem.ORIGINALS_AWAY,
                    refused("too_many_copies", 429) to Copying.Problem.TOO_MANY_ORDERS,
                    refused("version_not_found") to Copying.Problem.VERSION_GONE,
                    refused("not_found") to Copying.Problem.SERVER,
                    ApiException.Unexpected(200) to Copying.Problem.SERVER,
                    unreachable() to Copying.Problem.OFFLINE,
                )
            for ((failure, problem) in failures) {
                server.order = { throw failure }
                copying.order(full)
                while (asking.isOrdering) delay(1)
                assertEquals(problem, asking.problem)
            }
            server.order = { null }
            copying.order(full)
            while (asking.isOrdering) delay(1)
            assertEquals(Copying.Problem.GONE, asking.problem)
            assertEquals("the question is still open", asking, copying.state)
            assertEquals(0, leftovers())
        }

    @Test
    fun `tells how many failed and gives the others`() =
        test { copying ->
            server.failed = setOf(CopyItem(2))
            server.save = { item, directory ->
                if (item == CopyItem(3)) null else SavedFile(directory.resolve("a").apply { writeText("a") }, null)
            }
            copying.start(count = 3)
            val ready = copying.reach<Copying.State.Ready>()
            assertEquals("one was not made, one is gone since", 2, ready.failed)
            assertEquals(listOf("*/*"), ready.files.map { (it as Handed.Saved).mimeType })
            assertEquals(listOf(CopyItem(1), CopyItem(3)), server.saved)
            copying.dismiss()
            assertEquals("somebody would not send so few", 0, leftovers())
        }

    @Test
    fun `without a single copy there is nothing to give`() =
        test { copying ->
            server.failed = setOf(CopyItem(1), CopyItem(2))
            copying.start()
            val failed = copying.reach<Copying.State.Failed>()
            assertEquals(Copying.Problem.NONE_MADE, failed.problem)
            assertEquals(listOf("c1"), server.forgotten)
        }

    @Test
    fun `whoever gives up leaves nothing behind`() =
        test { copying ->
            val writing = CompletableDeferred<Unit>()
            server.save = { _, directory ->
                directory.resolve("partial").writeText("part")
                writing.complete(Unit)
                CompletableDeferred<SavedFile>().await()
            }
            copying.start()
            writing.await()
            copying.dismiss()
            assertNull(copying.state)
            assertEquals(listOf("c1"), server.forgotten)
            assertEquals(0, leftovers())
        }

    @Test
    fun `asks less often the longer it takes, yet long before the server gives up on it`() =
        test { copying ->
            val asked = mutableListOf<Long>()
            server.progress = {
                asked += currentTime
                CopyProgress(2, if (asked.size < 20) 0 else 2, emptySet())
            }
            copying.start()
            copying.reach<Copying.State.Ready>()
            val pauses = asked.zipWithNext { a, b -> b - a }
            assertEquals(500L, pauses.first())
            assertEquals(5_000L, pauses.last())
            assertEquals(pauses.sorted(), pauses)
        }

    @Test
    fun `gets over a connection that is gone for a moment`() =
        test { copying ->
            var broken = 0
            val progress = server.progress
            server.progress = { if (broken++ < 5) throw unreachable() else progress(it) }
            val save = server.save
            server.save = { item, directory -> if (broken++ < 9) throw unreachable() else save(item, directory) }
            copying.start()
            assertEquals(2, copying.reach<Copying.State.Ready>().files.size)
            assertEquals("the same copies all the time", 1, server.ordered.size)
        }

    @Test
    fun `goes on where it stopped once the server is back`() =
        test { copying ->
            var isGone = true
            val save = server.save
            server.save = { item, directory ->
                if (item == CopyItem(2) && isGone) throw unreachable()
                save(item, directory)
            }
            val before = currentTime
            copying.start()
            val failed = copying.reach<Copying.State.Failed>()
            assertEquals(Copying.Problem.OFFLINE, failed.problem)
            assertTrue(currentTime - before >= 2.minutes.inWholeMilliseconds)
            assertEquals("they may still be there", emptyList<String>(), server.forgotten)

            isGone = false
            copying.retry()
            assertEquals(2, copying.reach<Copying.State.Ready>().files.size)
            assertEquals("the first one is not fetched again", listOf(CopyItem(1), CopyItem(2)), server.saved)
            assertEquals(1, server.ordered.size)
        }

    @Test
    fun `orders anew what the server let go of while the app slept, but not forever`() =
        test { copying ->
            val progress = server.progress
            var lost = 1
            server.progress = { if (lost-- > 0) throw refused("copy_not_found") else progress(it) }
            copying.start(full)
            assertEquals(2, copying.reach<Copying.State.Ready>().files.size)
            assertEquals(listOf(full, full), server.ordered)

            server.ordered.clear()
            server.progress = { throw refused("copy_not_found") }
            copying.start()
            assertEquals(Copying.Problem.LOST, copying.reach<Copying.State.Failed>().problem)
            assertEquals(4, server.ordered.size)

            server.progress = {
                server.order = { null }
                throw refused("copy_not_found")
            }
            server.order = { CopyOrder("c", mapOf(1L to "1")) }
            copying.start()
            assertEquals("one is gone", Copying.Problem.GONE, copying.reach<Copying.State.Failed>().problem)
        }

    @Test
    fun `gets a photo in each version, in the order they were ticked in, and tells how many of them failed`() =
        test { copying ->
            val turned = PhotoState(PhotoEdit.NONE.copy(quarterTurns = 1), "{}")
            val both = small.copy(versions = listOf(turned, PhotoState.ORIGINAL))
            copying.start(both, count = 1)
            assertEquals(2, copying.reach<Copying.State.Making>().total)
            val ready = copying.reach<Copying.State.Ready>()
            assertEquals(listOf("copy 1 as 0", "copy 1 as 1"), ready.files.map { (it as Handed.Saved).file.readText() })
            assertEquals(0, ready.failed)
            copying.handedOver()

            server.failed = setOf(CopyItem(1, 0))
            copying.start(both, count = 1)
            val rest = copying.reach<Copying.State.Ready>()
            assertEquals(1, rest.failed)
            assertEquals(listOf("copy 1 as 1"), rest.files.map { (it as Handed.Saved).file.readText() })
            copying.dismiss()

            server.failed = setOf(CopyItem(1, 0), CopyItem(1, 1))
            copying.start(both, count = 1)
            assertEquals("told as several", 2, copying.reach<Copying.State.Failed>().count)
        }

    @Test
    fun `asks again when a version was dropped while the app slept`() =
        test { copying ->
            server.progress = {
                server.order = { throw refused("version_not_found") }
                throw refused("copy_not_found")
            }
            val wish = small.copy(versions = listOf(PhotoState.ORIGINAL))
            copying.start(wish, count = 1)
            assertEquals(Copying.Problem.VERSION_GONE, copying.reach<Copying.State.Failed>().problem)
            copying.retry()
            assertEquals("with the same ticked", wish, copying.reach<Copying.State.Asking>().wish)
        }

    @Test
    fun `asks again after what a smaller size may help with, as it was asked before`() =
        test { copying ->
            val failures =
                mapOf(
                    refused("copy_too_large", 400) to Copying.Problem.TOO_LARGE,
                    refused("insufficient_storage", 507) to Copying.Problem.SERVER_FULL,
                    NoRoom(IOException()) to Copying.Problem.PHONE_FULL,
                )
            for ((failure, problem) in failures) {
                server.forgotten.clear()
                server.save = { _, _ -> throw failure }
                copying.start(full)
                val failed = copying.reach<Copying.State.Failed>()
                assertEquals(problem, failed.problem)
                assertTrue(failed.isFullSize && problem.isOfSize)
                assertEquals("there is no use for them", 1, server.forgotten.size)
                copying.retry()
                val asking = copying.reach<Copying.State.Asking>()
                assertEquals(full to failed.subject, asking.wish to asking.subject)
                assertEquals(0, leftovers())
            }
            server.save = { _, _ -> throw refused("copy_too_large", 400) }
            copying.start(small)
            assertFalse(copying.reach<Copying.State.Failed>().isFullSize)
        }

    @Test
    fun `knows what it copies, in the order of the page`() {
        val timeline =
            timelineOf(
                *daily(listOf(10, 20, 30, 40)),
                flags = mapOf(20L to Timeline.VIDEO, 30L to Timeline.LIVE, 40L to Timeline.VIDEO),
            )
        assertEquals(CopySubject(listOf(10, 20, 30), 1, 1), copySubject(timeline, longArrayOf(30, 10, 20, 99)))
        assertFalse(copySubject(timeline, longArrayOf(10, 20)).isOnlyVideos)
        assertTrue(copySubject(timeline, longArrayOf(20, 40)).isOnlyVideos)
    }

    @Test
    fun `a text on photos has something in it, but not too much`() {
        assertNull(textProblem(" Anna "))
        assertEquals(R.string.copies_text_missing, textProblem("  "))
        assertNull("the server counts characters, not halves of them", textProblem("𝄞".repeat(80)))
        assertEquals(R.string.copies_text_long, textProblem("a".repeat(81)))
        assertNull(textProblem(" " + "a".repeat(80) + " "))
    }
}
