package elea.android.ui.albums

import androidx.annotation.StringRes
import elea.android.R
import elea.android.ui.components.fits
import elea.android.ui.components.nameOf
import elea.store.AlbumLink
import elea.store.AlbumLinkChange
import elea.store.Becomes
import elea.store.LinkAccess
import elea.store.NewAlbumLink
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId

/** The server counts a password's length in bytes. */
private const val MIN_PASSWORD = 10
private const val MAX_PASSWORD = 1024

/** What a user fills in for a link. Not a data class, whose text would show the password. */
internal class LinkDraft(
    val label: CharSequence,
    val expires: Boolean,
    /** The last day the link works on, where the user is. */
    val lastDay: LocalDate,
    val protects: Boolean,
    val password: CharSequence,
    val allowDownloads: Boolean,
    val access: LinkAccess,
    /** Whether downloads are the originals; null for a server where they always are. */
    val originals: Boolean?,
) {
    /** What is wrong, except with what the [saved] link has already. */
    fun errors(
        today: LocalDate,
        zone: ZoneId,
        saved: AlbumLink? = null,
    ): LinkErrors {
        val isOver = lastDay < today && lastDay != saved?.lastDay(zone)
        return LinkErrors(
            label = R.string.name_too_long.takeUnless { fits(nameOf(label)) },
            lastDay = R.string.link_expiry_past.takeIf { expires && isOver },
            password = if (protects && !keepsPassword(saved)) passwordProblem(password) else null,
        )
    }

    /** The link as the server makes it, from a draft without errors. */
    fun link(
        zone: ZoneId,
        acceptsFuturePhotos: Boolean = false,
    ): NewAlbumLink {
        val allowDownloads = allowDownloads && access.shows
        return NewAlbumLink(
            label = nameOf(label).ifEmpty { null },
            expiresAt = if (expires) endOf(lastDay, zone) else null,
            password = if (protects) password.toString() else null,
            allowDownloads = allowDownloads,
            access = access,
            acceptsFuturePhotos = acceptsFuturePhotos,
            originals = originals?.let { it && allowDownloads },
        )
    }

    /** What this changes about the [saved] link, from a draft without errors. */
    fun changeOf(
        saved: AlbumLink,
        zone: ZoneId,
    ): AlbumLinkChange {
        val label = nameOf(label).ifEmpty { null }
        val lastDay = lastDay.takeIf { expires }
        // Not allowed unseen for a link that shows nothing now and may later.
        val allowDownloads = allowDownloads && (access.shows || saved.allowDownloads)
        return AlbumLinkChange(
            label = Becomes(label).takeIf { label != saved.label },
            expiresAt = Becomes(lastDay?.let { endOf(it, zone) }).takeIf { lastDay != saved.lastDay(zone) },
            password = Becomes(if (protects) password.toString() else null).takeIf { changesPassword(saved) },
            allowDownloads = allowDownloads.takeIf { it != saved.allowDownloads },
            access = access.takeIf { it != saved.access },
            originals = originals.takeIf { it != saved.originals },
        )
    }

    private fun changesPassword(saved: AlbumLink) = if (protects) !keepsPassword(saved) else saved.hasPassword

    /** An empty field stands for the password a link has, which nobody can look up. */
    private fun keepsPassword(saved: AlbumLink?) = saved?.hasPassword == true && password.isEmpty()
}

/** What is wrong with a [LinkDraft], as texts. */
internal data class LinkErrors(
    @StringRes val label: Int? = null,
    @StringRes val lastDay: Int? = null,
    @StringRes val password: Int? = null,
) {
    val none: Boolean get() = this == LinkErrors()
}

/** The last day a new link gets, so that none stays open because it was forgotten; the user can choose otherwise. */
internal fun suggestedLastDay(today: LocalDate): LocalDate = today.plusDays(30)

/** The last day on which the link works, where the user is. */
internal fun AlbumLink.lastDay(zone: ZoneId): LocalDate? =
    expiresAt?.let { Instant.ofEpochMilli(it).atZone(zone).toLocalDate() }

/** A link works until its last day ends where the user is. */
private fun endOf(
    day: LocalDate,
    zone: ZoneId,
) = day
    .atTime(23, 59, 59)
    .atZone(zone)
    .toInstant()
    .toEpochMilli()

@StringRes
private fun passwordProblem(password: CharSequence): Int? {
    val bytes = password.toString().encodeToByteArray().size
    return when {
        bytes < MIN_PASSWORD -> R.string.link_password_short
        bytes > MAX_PASSWORD -> R.string.link_password_long
        else -> null
    }
}
