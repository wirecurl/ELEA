package elea.store

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import kotlin.time.Duration.Companion.seconds

class RefusalsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val file by lazy { folder.root.resolve("refusals.json") }
    private val edit = RefusedChange("picture_changed", isEdit = true)
    private val album = RefusedChange("asset_trashed", LeftOut("Summer", 2))

    /** The refusals as an app has them from its start until its end, with all it began to write. */
    private fun <T> running(block: suspend (Refusals) -> T): T =
        runBlocking {
            val scope = CoroutineScope(Job())
            val result = withTimeout(5.seconds) { block(Refusals(file, scope)) }
            scope.coroutineContext.job.children
                .forEach { it.join() }
            scope.coroutineContext.job.cancelAndJoin()
            result
        }

    @Test
    fun `what was refused before the app was closed is told when it is open again, once`() {
        running {
            it.add(edit)
            it.add(album)
        }
        assertEquals(edit, running { it.told.first() })
        assertEquals(
            listOf(album, edit),
            running {
                it.add(edit)
                it.told.take(2).toList()
            },
        )
        assertEquals("[]", file.readText())
    }

    @Test
    fun `a file nobody can read is as good as none`() {
        file.writeText("[{")
        assertEquals(
            edit,
            running {
                it.add(edit)
                it.told.first()
            },
        )
    }

    @Test
    fun `without room to keep it, it is told while the app is open`() {
        assertTrue(file.resolveSibling("refusals.json.new").mkdir())
        assertEquals(
            edit,
            running {
                it.add(edit)
                it.told.first()
            },
        )
    }
}
