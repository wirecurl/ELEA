package elea.android.ui.albums

import elea.android.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId

class LinkDraftTest {
    private val today = LocalDate.of(2026, 3, 29)
    private val berlin = ZoneId.of("Europe/Berlin")

    private fun draft(
        label: String = "",
        lastDay: LocalDate? = null,
        password: String = "",
        expires: Boolean = lastDay != null,
        protects: Boolean = password != "",
    ) = LinkDraft(label, expires, lastDay, protects, password, allowDownloads = false)

    @Test
    fun `an empty draft is a link for good without a password`() {
        assertTrue(draft().errors(today).none)
        val link = draft(label = "  ").link(berlin)
        assertNull(link.label)
        assertNull(link.expiresAt)
        assertNull(link.password)
        assertFalse(link.allowDownloads)
    }

    @Test
    fun `works until the last day ends where the user is, also on a day with 23 hours`() {
        val link = draft(label = " Grandma ", lastDay = today, password = "correct horse").link(berlin)
        assertEquals(Instant.parse("2026-03-29T21:59:59Z").toEpochMilli(), link.expiresAt)
        assertEquals("Grandma", link.label)
        assertEquals("correct horse", link.password)
    }

    @Test
    fun `accepts photos nobody has looked at only when told so`() {
        assertFalse(draft().link(berlin).acceptsFuturePhotos)
        assertTrue(draft().link(berlin, acceptsFuturePhotos = true).acceptsFuturePhotos)
    }

    @Test
    fun `needs a day that is not over`() {
        assertEquals(LinkErrors(lastDay = R.string.link_expiry_missing), draft(expires = true).errors(today))
        assertTrue(draft(lastDay = today).errors(today).none)
        assertEquals(
            LinkErrors(lastDay = R.string.link_expiry_past),
            draft(lastDay = today.minusDays(1)).errors(today),
        )
    }

    @Test
    fun `counts a password in bytes as the server does`() {
        fun problem(password: String) = draft(password = password, protects = true).errors(today).password
        assertEquals(R.string.link_password_short, problem(""))
        assertEquals(R.string.link_password_short, problem("123456789"))
        assertNull(problem("üüüüü"))
        assertNull(problem("a".repeat(1024)))
        assertEquals(R.string.link_password_long, problem("ü".repeat(513)))
    }

    @Test
    fun `what is switched off does not count, whatever was typed`() {
        val draft = draft(lastDay = today.minusDays(1), expires = false, password = "short", protects = false)
        assertTrue(draft.errors(today).none)
        assertNull(draft.link(berlin).expiresAt)
        assertNull(draft.link(berlin).password)
    }

    @Test
    fun `a label is as long as a name at most`() =
        assertEquals(LinkErrors(label = R.string.name_too_long), draft(label = "a".repeat(101)).errors(today))
}
