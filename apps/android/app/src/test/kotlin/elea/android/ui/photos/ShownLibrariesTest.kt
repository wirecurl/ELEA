package elea.android.ui.photos

import androidx.compose.runtime.saveable.SaverScope
import elea.store.Scope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ShownLibrariesTest {
    @Test
    fun `both are shown until one is chosen`() {
        val shown = ShownLibraries()

        assertFalse(shown.leavesOut)
        shown.scope = Scope.SHARED
        assertTrue(shown.leavesOut)
    }

    @Test
    fun `a restored choice stays while it is not known yet whether there is a shared library, and with one`() {
        val before = ShownLibraries().apply { scope = Scope.PERSONAL }
        val saved = with(ShownLibraries.Saver) { SaverScope { true }.save(before) }
        val shown = checkNotNull(ShownLibraries.Saver.restore(checkNotNull(saved)))

        assertEquals(Scope.PERSONAL, shown.scope)
        assertFalse(shown.hasChoice)
        shown.knows(hasShared = true)
        assertEquals(Scope.PERSONAL, shown.scope)
        assertTrue(shown.hasChoice)
    }

    @Test
    fun `who leaves the shared library sees everything again and has nothing to choose`() {
        for (scope in Scope.entries) {
            val shown = ShownLibraries(scope)
            shown.knows(hasShared = true)
            shown.knows(hasShared = false)

            assertFalse(shown.leavesOut)
            assertFalse(shown.hasChoice)
        }
    }
}
