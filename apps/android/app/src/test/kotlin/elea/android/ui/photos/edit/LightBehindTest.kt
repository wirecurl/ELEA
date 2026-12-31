package elea.android.ui.photos.edit

import elea.core.ApiException
import elea.store.SensorLight
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File
import java.io.IOException

@OptIn(ExperimentalCoroutinesApi::class)
class LightBehindTest {
    private val kept = SensorLight.Found(File("kept"), "{}")
    private val anew = SensorLight.Found(File("anew"), "{}")
    private val asked = ArrayList<Boolean>()

    /** What there is for a phone that has [kept] and a server that [says] this. */
    private fun light(
        kept: SensorLight?,
        says: suspend () -> SensorLight?,
    ) = lightFrom { fetch ->
        asked += fetch
        if (fetch) says() else kept
    }

    @Test
    fun `what the phone has is there at once, and then what the server says`() =
        runTest {
            val server = CompletableDeferred<SensorLight?>()
            val found = ArrayList<SensorLight>()
            backgroundScope.launch { light(kept, server::await).toList(found) }
            runCurrent()
            assertEquals(listOf<SensorLight>(kept), found)
            server.complete(SensorLight.Refused)
            runCurrent()
            assertEquals(listOf(kept, SensorLight.Refused), found)
        }

    @Test
    fun `a photo without light has none, and nobody asks twice`() =
        runTest {
            assertEquals(emptyList<SensorLight>(), light(kept = null) { null }.toList())
            assertEquals(listOf(false, true), asked)
        }

    @Test
    fun `a server out of reach is asked a few times and then left alone, without a word`() =
        runTest {
            val unreachable = ApiException.Unreachable(IOException())
            assertEquals(listOf(kept), light(kept) { throw unreachable }.toList())
            assertEquals(4, asked.count { it })
            assertEquals(42_000L, currentTime)

            var failures = 2
            assertEquals(listOf(anew), light(kept = null) { if (failures-- > 0) throw unreachable else anew }.toList())
        }

    @Test
    fun `the light stays once the server has said all, until the editor is hidden`() =
        runTest {
            var shown: SensorLight? = null
            val editor = launch { light(kept) { anew }.hold(take = { shown = it }, letGo = { shown = null }) }
            runCurrent()
            assertEquals(anew, shown)
            editor.cancelAndJoin()
            assertEquals(null, shown)
        }
}
