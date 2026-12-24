package elea.android.ui.albums

import elea.android.R
import elea.store.LinkAccess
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
        lastDay: LocalDate = suggestedLastDay(today),
        password: String = "",
        expires: Boolean = true,
        protects: Boolean = password != "",
        allowDownloads: Boolean = false,
        access: LinkAccess = LinkAccess.VIEW,
    ) = LinkDraft(label, expires, lastDay, protects, password, allowDownloads, access)

    @Test
    fun `a new link works for thirty days without a password`() {
        assertTrue(draft().errors(today).none)
        val link = draft(label = "  ").link(berlin)
        assertNull(link.label)
        assertEquals(Instant.parse("2026-04-28T21:59:59Z").toEpochMilli(), link.expiresAt)
        assertNull(link.password)
        assertFalse(link.allowDownloads)
        assertEquals(LinkAccess.VIEW, link.access)
    }

    @Test
    fun `allows no downloads where nothing is shown, whatever was switched on before`() {
        fun link(access: LinkAccess) = draft(allowDownloads = true, access = access).link(berlin)
        assertTrue(link(LinkAccess.VIEW_AND_ADD).allowDownloads)
        assertFalse(link(LinkAccess.ADD).allowDownloads)
        assertEquals(LinkAccess.ADD, link(LinkAccess.ADD).access)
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
