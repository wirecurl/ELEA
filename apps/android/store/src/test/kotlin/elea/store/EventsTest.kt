package elea.store

import okio.Buffer
import org.junit.Assert.assertEquals
import org.junit.Test
import kotlin.time.Duration.Companion.seconds

class EventsTest {
    private fun events(text: String): Int {
        var events = 0
        readEvents(Buffer().writeUtf8(text)) { events += 1 }
        return events
    }

    @Test
    fun `counts change events, with either line ending`() {
        assertEquals(2, events(": hi\n\nevent: change\ndata: {\"seq\":4}\n\nevent:change\r\ndata:{\"seq\":5}\r\n\r\n"))
    }

    @Test
    fun `ignores comments, other events and events without data`() {
        assertEquals(0, events(": hello\n\nevent: other\ndata: 1\n\nevent: change\n\ndata: 2\n\n"))
    }

    @Test
    fun `an event cut off before its blank line does not count`() {
        assertEquals(0, events("event: change\ndata: 3\n"))
        assertEquals(1, events("event: change\ndata: 3\n\nevent: cha"))
    }

    @Test
    fun `gives up on a line without end`() {
        assertEquals(0, events("x".repeat(70_000) + "\nevent: change\ndata: 1\n\n"))
    }

    @Test
    fun `waits longer after each failure, for five minutes at most`() {
        assertEquals(listOf(2, 4, 8, 16).map { it.seconds }, (1..4).map(::backoff))
        assertEquals(300.seconds, backoff(9))
        assertEquals(300.seconds, backoff(Int.MAX_VALUE))
    }
}
