package elea.android.ui.people

import elea.core.ApiException
import elea.store.Face
import elea.store.SuggestedFaces
import elea.store.Suggestions
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import java.io.IOException

class ReviewTest {
    private fun suggested(
        name: String,
        count: Int,
        vararg keys: Long,
    ) = SuggestedFaces(person(name), keys.map { Face(it, 0) }, count)

    private val some =
        Suggestions(
            listOf(person("Anna") to person("Ben")),
            listOf(suggested("Anna", 40, 1, 2, 3), suggested("Ben", 1, 4)),
        )

    private fun Review.asked() = suggestions?.faces?.map { Triple(it.person.person.name, it.count, it.faces.size) }

    @Test
    fun `what was answered is not asked again, also without the server`() =
        runTest {
            val review = Review { some }
            review.leaveOut(setOf(1))
            assertNull("nothing is known yet", review.suggestions)

            review.load()
            review.leaveOut(setOf(2, 4))
            assertEquals(listOf(Triple("Anna", 39, 2)), review.asked())
            assertEquals(some.alike, review.suggestions?.alike)
        }

    @Test
    fun `the questions stay when they cannot be asked for again`() =
        runTest {
            val offline = ApiException.Unreachable(IOException())
            var works = false
            val review = Review { if (works) some else throw offline }
            review.load()
            assertSame(offline, review.failure)
            assertNull(review.suggestions)

            works = true
            review.load()
            assertNull(review.failure)
            works = false
            review.load()
            assertSame(some, review.suggestions)
        }
}
