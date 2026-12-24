package elea.android.ui.albums

import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import elea.android.R
import elea.core.ApiException
import elea.store.AlbumCriteria
import elea.store.AlbumRule
import elea.store.RuleTime
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.IOException
import java.time.LocalDate

@OptIn(ExperimentalCoroutinesApi::class)
class SmartAlbumModelTest {
    private val offline = ApiException.Unreachable(IOException())
    private val today = LocalDate.of(2026, 5, 31)

    /** What was to be saved: the name, the rule and whether the user accepts what others see. */
    private val sent = ArrayList<Triple<String, AlbumRule, Boolean>>()
    private var answer: suspend () -> String = { "album" }

    @Before
    fun start() = Dispatchers.setMain(UnconfinedTestDispatcher())

    @After
    fun stop() = Dispatchers.resetMain()

    private fun model(
        initial: AlbumCriteria = AlbumCriteria.NONE,
        isNew: Boolean = false,
    ) = SmartAlbumModel(initial, isNew, today) { name, criteria, accepts ->
        sent += Triple(name, criteria.rule, accepts)
        answer()
    }

    private fun refusal(code: String) = ApiException.Refused(409, code, emptyList(), null, "")

    @Test
    fun `nothing is sent before there is a name and a criterion`() {
        val model = model(isNew = true)
        assertNull(model.criteria)
        model.submit()
        assertTrue(model.hasTried)
        assertEquals(R.string.name_missing, model.nameProblem)

        model.rule = AlbumRule(favourites = true)
        model.submit()
        model.name.setTextAndPlaceCursorAtEnd("  Best ")
        model.rule = AlbumRule()
        model.submit()
        assertEquals("neither without the other", emptyList<Any>(), sent)

        model.rule = AlbumRule(favourites = true)
        model.submit()
        assertEquals(listOf(Triple("Best", AlbumRule(favourites = true), false)), sent)
        assertEquals("album", model.saved)
    }

    @Test
    fun `a wrong time is no criterion, and no reason to send the others`() {
        val model = model(AlbumCriteria.NONE.with(AlbumRule(favourites = true, time = RuleTime.Year(2020))))
        model.time = model.time.copy(year = "17")
        assertNull(model.criteria)
        model.submit()
        assertEquals(emptyList<Any>(), sent)

        model.time = model.time.copy(mode = TimeMode.ANY)
        assertEquals(AlbumRule(favourites = true), model.criteria?.rule)
    }

    @Test
    fun `asks before others see more, and sends again only when that is accepted`() {
        val rule = AlbumRule(favourites = true)
        val model = model(AlbumCriteria.NONE.with(rule))
        answer = { throw refusal("future_photos_not_accepted") }
        model.submit()
        assertTrue(model.asks)
        assertNull("that is no failure", model.failure)
        model.dismiss()
        assertFalse(model.asks || model.busy)

        model.submit()
        answer = { "album" }
        model.submit(acceptsFuturePhotos = true)
        assertFalse(model.asks)
        assertEquals("album", model.saved)
        assertEquals(listOf(false, false, true), sent.map { it.third })
    }

    @Test
    fun `says why it failed, keeps what was entered, and can be tried again`() {
        val model = model(AlbumCriteria.NONE.with(AlbumRule(favourites = true)))
        answer = { throw offline }
        model.submit()
        assertEquals(offline, model.failure)
        assertFalse(model.busy)
        assertEquals(AlbumRule(favourites = true), model.criteria?.rule)

        answer = { "album" }
        model.submit()
        assertNull(model.failure)
        assertEquals("album", model.saved)
    }

    @Test
    fun `is sent once however often it is tapped, also while the page goes`() {
        val model = model(AlbumCriteria.NONE.with(AlbumRule(favourites = true)))
        val reply = CompletableDeferred<String>()
        answer = { reply.await() }
        model.submit()
        model.submit()
        reply.complete("album")
        model.submit()
        assertEquals(1, sent.size)
    }
}
