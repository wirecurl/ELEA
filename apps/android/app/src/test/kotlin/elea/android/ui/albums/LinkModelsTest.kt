package elea.android.ui.albums

import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import elea.core.ApiException
import elea.store.AlbumLink
import elea.store.AlbumLinkChange
import elea.store.Becomes
import elea.store.NewAlbumLink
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
import java.time.Instant
import java.time.ZonedDateTime

@OptIn(ExperimentalCoroutinesApi::class)
class LinkModelsTest {
    private val offline = ApiException.Unreachable(IOException())

    @Before
    fun start() = Dispatchers.setMain(UnconfinedTestDispatcher())

    @After
    fun stop() = Dispatchers.resetMain()

    private fun link(id: String) = AlbumLink(id, null, 0, null, hasPassword = false, allowDownloads = false)

    private fun refusal(code: String) = ApiException.Refused(404, code, emptyList(), null, "")

    private val new = NewAlbumLink(null, null, null, false)

    @Test
    fun `a link ends soon in its last week, by the days where the user is`() {
        val now = ZonedDateTime.parse("2026-03-22T23:30:00+01:00[Europe/Berlin]")

        fun state(end: String?) = link("a").copy(expiresAt = end?.let { Instant.parse(it).toEpochMilli() }).stateAt(now)
        assertEquals(LinkState.WORKS, state(null))
        assertEquals(LinkState.EXPIRED, state("2026-03-22T22:30:00Z"))
        assertEquals(LinkState.SOON, state("2026-03-22T22:30:01Z"))
        // The clocks go forward on the last of the seven days.
        assertEquals(LinkState.SOON, state("2026-03-29T21:59:59Z"))
        assertEquals(LinkState.WORKS, state("2026-03-29T22:00:00Z"))
    }

    @Test
    fun `keeps the links it has when the server cannot be asked again`() {
        var answer: () -> List<AlbumLink> = { throw offline }
        val model = AlbumLinksModel({ answer() }, {})
        model.refresh()
        assertNull(model.links)
        assertEquals(offline, model.failure)

        answer = { listOf(link("a")) }
        model.refresh()
        assertNull(model.failure)
        answer = { throw offline }
        model.refresh()
        assertEquals(listOf(link("a")), model.links)
        assertEquals(offline, model.failure)
    }

    @Test
    fun `a revoked link goes, also when someone else was faster, and stays when that failed`() {
        var fails: ApiException? = null
        // As if the server could not be asked for the list any more.
        var listed = false
        val model =
            AlbumLinksModel(
                { if (listed) throw offline else listOf("a", "b", "c").map(::link).also { listed = true } },
                { fails?.let { throw it } },
            )
        model.refresh()
        val said = ArrayList<ApiException?>()

        model.revoke(link("a"), said::add)
        fails = refusal("link_not_found")
        model.revoke(link("b"), said::add)
        fails = offline
        model.revoke(link("c"), said::add)

        assertEquals(listOf(link("c")), model.links)
        assertEquals(listOf(null, "link_not_found", null), said.map { (it as? ApiException.Refused)?.code })
        assertEquals(offline, said.last())
        assertNull(model.revoking)
    }

    @Test
    fun `one link is revoked at a time`() {
        val gate = CompletableDeferred<Unit>()
        val asked = ArrayList<String>()
        val model =
            AlbumLinksModel({ emptyList() }, {
                asked += it
                gate.await()
            })
        model.revoke(link("a")) {}
        model.revoke(link("b")) {}
        assertEquals("a", model.revoking)
        gate.complete(Unit)
        assertEquals(listOf("a"), asked)
    }

    @Test
    fun `makes a link once and forgets the password`() {
        val gate = CompletableDeferred<String>()
        var asked = 0
        val model =
            LinkFormModel<NewAlbumLink, String> {
                asked += 1
                gate.await()
            }
        model.password.setTextAndPlaceCursorAtEnd("correct horse")
        model.send(new)
        model.send(new)
        assertTrue(model.busy)
        gate.complete("https://photos.example.com/s/t")
        model.send(new)

        assertEquals(1, asked)
        assertFalse(model.busy)
        assertEquals("https://photos.example.com/s/t", model.answer)
        assertEquals("", model.password.text.toString())
    }

    @Test
    fun `what was not done can be tried again with the same password`() {
        var fails: ApiException? = offline
        val model = LinkFormModel<AlbumLinkChange, Unit> { fails?.let { throw it } }
        val change = AlbumLinkChange(password = Becomes("correct horse"))
        model.password.setTextAndPlaceCursorAtEnd("correct horse")
        for (failure in listOf(offline, refusal("link_not_found"))) {
            fails = failure
            model.send(change)
            assertEquals(failure, model.failure)
            assertNull(model.answer)
            assertEquals("correct horse", model.password.text.toString())
        }

        fails = null
        model.send(change)
        assertNull(model.failure)
        assertEquals(Unit, model.answer)
    }
}
