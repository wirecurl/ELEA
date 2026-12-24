package elea.android.ui.photos.edit

import elea.core.ApiException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

@OptIn(ExperimentalCoroutinesApi::class)
class NewPresetsTest {
    private val made = mutableListOf<Triple<String, String?, String>>()
    private var answer = CompletableDeferred<Unit>()

    @Test
    fun `a preset is saved once, and the user asked until it is`() =
        runTest {
            val presets =
                NewPresets(backgroundScope) { name, group, adjustments ->
                    made += Triple(name, group, adjustments)
                    answer.await()
                }
            presets.open()
            repeat(2) { presets.save("Warm", null, "{}") }
            runCurrent()
            presets.close()
            assertTrue("it cannot be called off", presets.isOpen && presets.isSaving)
            val failure = ApiException.Unreachable(IOException())
            answer.completeExceptionally(failure)
            runCurrent()
            assertEquals(failure, presets.failure)
            assertTrue("what was typed is still there", presets.isOpen && !presets.isSaving)

            answer = CompletableDeferred(Unit)
            presets.save("Warm", "Mine", "{}")
            assertNull(presets.failure)
            assertEquals("Warm", presets.saved.first())
            assertFalse(presets.isOpen)
            assertEquals(listOf(Triple("Warm", null, "{}"), Triple("Warm", "Mine", "{}")), made)
        }
}
