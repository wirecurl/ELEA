package elea.android.ui.albums

import elea.android.R
import elea.store.AlbumLink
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
        originals: Boolean? = false,
    ) = LinkDraft(label, expires, lastDay, protects, password, allowDownloads, access, originals)

    @Test
    fun `a new link works for thirty days without a password`() {
        assertTrue(draft().errors(today, berlin).none)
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
    fun `gives the originals only when told so, and an older server is not told anything`() {
        fun originals(
            chosen: Boolean?,
            allowDownloads: Boolean = true,
            access: LinkAccess = LinkAccess.VIEW,
        ) = draft(allowDownloads = allowDownloads, access = access, originals = chosen).link(berlin).originals
        assertEquals(false, originals(false))
        assertEquals(true, originals(true))
        assertEquals("nothing can be downloaded", false, originals(true, allowDownloads = false))
        assertEquals(false, originals(true, access = LinkAccess.ADD))
        assertNull(originals(null))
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
        assertTrue(draft(lastDay = today).errors(today, berlin).none)
        assertEquals(
            LinkErrors(lastDay = R.string.link_expiry_past),
            draft(lastDay = today.minusDays(1)).errors(today, berlin),
        )
    }

    @Test
    fun `counts a password in bytes as the server does`() {
        fun problem(password: String) = draft(password = password, protects = true).errors(today, berlin).password
        assertEquals(R.string.link_password_short, problem(""))
        assertEquals(R.string.link_password_short, problem("123456789"))
        assertNull(problem("üüüüü"))
        assertNull(problem("a".repeat(1024)))
        assertEquals(R.string.link_password_long, problem("ü".repeat(513)))
    }

    @Test
    fun `what is switched off does not count, whatever was typed`() {
        val draft = draft(lastDay = today.minusDays(1), expires = false, password = "short", protects = false)
        assertTrue(draft.errors(today, berlin).none)
        assertNull(draft.link(berlin).expiresAt)
        assertNull(draft.link(berlin).password)
    }

    @Test
    fun `a label is as long as a name at most`() =
        assertEquals(LinkErrors(label = R.string.name_too_long), draft(label = "a".repeat(101)).errors(today, berlin))

    private fun millis(text: String) = Instant.parse(text).toEpochMilli()

    /** Ends with the last second of 5 April in Berlin. */
    private val saved =
        AlbumLink("a", "Grandma", 0, millis("2026-04-05T21:59:59Z"), hasPassword = true, allowDownloads = true)

    /** What the form of [link] holds before the user touched it. */
    private fun untouched(link: AlbumLink) =
        draft(
            label = link.label.orEmpty(),
            lastDay = link.lastDay(berlin) ?: suggestedLastDay(today),
            expires = link.expiresAt != null,
            protects = link.hasPassword,
            allowDownloads = link.allowDownloads,
            access = link.access,
            originals = link.originals,
        )

    private fun LinkDraft.with(
        label: CharSequence = this.label,
        expires: Boolean = this.expires,
        lastDay: LocalDate = this.lastDay,
        protects: Boolean = this.protects,
        password: CharSequence = this.password,
        allowDownloads: Boolean = this.allowDownloads,
        access: LinkAccess = this.access,
        originals: Boolean? = this.originals,
    ) = LinkDraft(label, expires, lastDay, protects, password, allowDownloads, access, originals)

    /** The fields that change, by their names on the server. */
    private fun changes(
        draft: LinkDraft,
        link: AlbumLink = saved,
    ): Map<String, Any?> {
        assertEquals(LinkErrors(), draft.errors(today, berlin, link))
        val change = draft.changeOf(link, berlin)
        return buildMap {
            change.label?.let { put("label", it.value) }
            change.expiresAt?.let { put("expiresAt", it.value) }
            change.password?.let { put("password", it.value) }
            change.allowDownloads?.let { put("allowDownloads", it) }
            change.access?.let { put("access", it) }
            change.originals?.let { put("originals", it) }
            assertEquals(isEmpty(), change.isEmpty)
        }
    }

    @Test
    fun `an untouched link changes nothing, whatever it is`() {
        val links =
            listOf(
                saved,
                saved.copy(label = null, expiresAt = null, hasPassword = false, allowDownloads = false),
                saved.copy(expiresAt = millis("2026-03-01T12:00:00Z")),
                // Made elsewhere to end at some hour of a day, which the form cannot show.
                saved.copy(expiresAt = millis("2026-04-05T09:30:00Z")),
                saved.copy(access = LinkAccess.VIEW_AND_ADD),
                saved.copy(access = LinkAccess.ADD),
                saved.copy(originals = false),
            )
        for (link in links) assertEquals(emptyMap<String, Any?>(), changes(untouched(link), link))
    }

    @Test
    fun `only what was changed goes to the server, and what was taken away as nothing`() {
        val draft = untouched(saved)
        assertEquals(mapOf("label" to "Ben"), changes(draft.with(label = " Ben ")))
        assertEquals(mapOf("allowDownloads" to false), changes(draft.with(allowDownloads = false)))
        assertEquals(mapOf("access" to LinkAccess.VIEW_AND_ADD), changes(draft.with(access = LinkAccess.VIEW_AND_ADD)))
        assertEquals(
            mapOf("expiresAt" to millis("2026-04-06T21:59:59Z")),
            changes(draft.with(lastDay = LocalDate.of(2026, 4, 6))),
        )
        assertEquals(
            mapOf("label" to null, "expiresAt" to null, "password" to null),
            changes(draft.with(label = "  ", expires = false, protects = false)),
        )
    }

    @Test
    fun `another choice of files goes to the server unless it knows none`() {
        val draft = untouched(saved)
        assertEquals(mapOf("originals" to false), changes(draft.with(originals = false)))
        val bare = saved.copy(originals = false)
        assertEquals(mapOf("originals" to true), changes(untouched(bare).with(originals = true), bare))
        assertEquals(mapOf("label" to "Ben"), changes(draft.with(label = "Ben", originals = null)))
    }

    @Test
    fun `an empty field keeps the password, and a new one has to be long enough`() {
        val draft = untouched(saved)
        assertEquals(mapOf("password" to "correct horse"), changes(draft.with(password = "correct horse")))
        // Typed before the user decided against a password.
        assertEquals(mapOf("password" to null), changes(draft.with(password = "short", protects = false)))
        val short = LinkErrors(password = R.string.link_password_short)
        assertEquals(short, draft.with(password = "short").errors(today, berlin, saved))

        val open = saved.copy(hasPassword = false)
        assertEquals(short, untouched(open).with(protects = true).errors(today, berlin, open))
        val protected = untouched(open).with(protects = true, password = "correct horse")
        assertEquals(mapOf("password" to "correct horse"), changes(protected, open))
        assertEquals(emptyMap<String, Any?>(), changes(protected.with(protects = false), open))
    }

    @Test
    fun `a link that has expired keeps its day or gets one that is not over`() {
        val expired = saved.copy(expiresAt = millis("2026-03-20T22:59:59Z"))
        val draft = untouched(expired)
        assertEquals(mapOf("label" to "Ben"), changes(draft.with(label = "Ben"), expired))
        assertEquals(
            LinkErrors(lastDay = R.string.link_expiry_past),
            draft.with(lastDay = today.minusDays(1)).errors(today, berlin, expired),
        )
        val end = millis("2026-03-29T21:59:59Z")
        assertEquals(mapOf("expiresAt" to end), changes(draft.with(lastDay = today), expired))
        assertEquals(mapOf("expiresAt" to null), changes(draft.with(expires = false), expired))
    }

    @Test
    fun `a link that never expired gets the day that is suggested`() {
        val lasting = saved.copy(expiresAt = null)
        assertEquals(
            mapOf("expiresAt" to millis("2026-04-28T21:59:59Z")),
            changes(untouched(lasting).with(expires = true), lasting),
        )
    }

    @Test
    fun `a link that shows nothing can lose its downloads but not get any`() {
        val draft = untouched(saved).with(access = LinkAccess.ADD)
        assertEquals(mapOf("access" to LinkAccess.ADD), changes(draft))
        assertEquals(
            mapOf("access" to LinkAccess.ADD, "allowDownloads" to false),
            changes(draft.with(allowDownloads = false)),
        )
        val without = saved.copy(allowDownloads = false)
        assertEquals(mapOf("access" to LinkAccess.ADD), changes(draft.with(allowDownloads = true), without))
    }
}
