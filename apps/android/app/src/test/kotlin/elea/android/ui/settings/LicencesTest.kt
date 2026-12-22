package elea.android.ui.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class LicencesTest {
    /** Everything in the version catalogue but the test libraries, which the app does not contain. */
    private val libraries =
        Regex("""module = "([^:"]+):([^"]+)"""")
            .findAll(File("../gradle/libs.versions.toml").readText())
            .map { it.groupValues[1] to it.groupValues[2] }
            .filterNot { (group, name) -> group == "junit" || name in TEST_LIBRARIES }
            .toList()

    @Test
    fun `the page lists every library of the app`() {
        assertTrue(libraries.isNotEmpty())
        val missing = libraries.filter { (group) -> Components.none { it.groups.any(group::startsWith) } }
        assertEquals(emptyList<Pair<String, String>>(), missing)
    }

    @Test
    fun `the app carries the text of every licence`() =
        Licence.entries.forEach {
            assertTrue(it.title, File("src/main/assets/licences/${it.file}").readText().length > 500)
        }

    private companion object {
        val TEST_LIBRARIES = setOf("kotlinx-coroutines-test", "okhttp-tls", "mockwebserver3")
    }
}
