package elea.android.ui.albums

import androidx.annotation.StringRes
import elea.android.R
import elea.android.ui.components.fits
import elea.android.ui.components.nameOf
import elea.store.LinkAccess
import elea.store.NewAlbumLink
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
) {
    fun errors(today: LocalDate): LinkErrors =
        LinkErrors(
            label = R.string.name_too_long.takeUnless { fits(nameOf(label)) },
            lastDay = R.string.link_expiry_past.takeIf { expires && lastDay < today },
            password = if (protects) passwordProblem(password) else null,
        )

    /** The link as the server makes it, from a draft without errors. */
    fun link(
        zone: ZoneId,
        acceptsFuturePhotos: Boolean = false,
    ): NewAlbumLink =
        NewAlbumLink(
            label = nameOf(label).ifEmpty { null },
            expiresAt = if (expires) endOf(lastDay, zone) else null,
            password = if (protects) password.toString() else null,
            allowDownloads = allowDownloads && access.shows,
            access = access,
            acceptsFuturePhotos = acceptsFuturePhotos,
        )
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
