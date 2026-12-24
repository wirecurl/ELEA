package elea.android.ui.guests

import android.content.res.Resources
import elea.android.R
import elea.android.ui.household.text
import elea.android.ui.photos.Labels
import elea.android.ui.photos.formatDuration
import elea.core.ApiException
import elea.store.Expiry
import elea.store.GuestBatch
import elea.store.GuestFile
import elea.store.GuestFileState

/** Which album files go to, and through which link they came. */
internal fun GuestBatch.about(resources: Resources): String =
    listOfNotNull(
        album?.let { resources.getString(R.string.guests_for_album, it) }
            ?: resources.getString(R.string.guests_album_gone),
        link?.let { resources.getString(R.string.guests_through, it) },
    ).joinToString(" · ")

/** What the user has already of what a guest sent; null for nothing. */
internal fun GuestFile.duplicateText(resources: Resources): String? =
    duplicate?.let {
        resources.getString(
            when {
                it.trashed && it.exact -> R.string.guests_duplicate_trashed
                it.trashed -> R.string.guests_similar_trashed
                it.exact -> R.string.guests_duplicate
                else -> R.string.guests_similar
            },
        )
    }

/** What there is to say of a file on its tile, without its length; null for nothing. */
internal fun GuestFile.note(
    resources: Resources,
    labels: Labels,
): String? =
    when (state) {
        GuestFileState.CHECKING -> {
            resources.getString(R.string.guests_checking)
        }

        GuestFileState.UNREADABLE -> {
            resources.getString(R.string.guests_unreadable)
        }

        GuestFileState.READY -> {
            (
                listOfNotNull(duplicateText(resources)) +
                    if (isRefused) labels.expiry(Expiry(deletedAt, by = null)) else emptyList()
            ).joinToString(" · ")
                .ifEmpty { null }
        }
    }

/** What a screen reader calls a file. */
internal fun GuestFile.name(
    resources: Resources,
    labels: Labels,
): String =
    listOfNotNull(
        resources.getString(if (isVideo) R.string.tile_video else R.string.tile_photo),
        durationMs?.takeIf { isVideo }?.let(::formatDuration),
        resources.getString(R.string.guests_named, batch.guest),
        note(resources, labels),
    ).joinToString()

/** Why some of the files cannot be accepted; null when all can. */
internal fun Acceptance.obstacle(
    resources: Resources,
    labels: Labels,
): String? {
    val reasons =
        listOf(R.string.guests_stay_checking to checking, R.string.guests_stay_unreadable to unreadable)
            .filter { (_, count) -> count > 0 }
            .map { (text, count) -> resources.getString(text, labels.number(count)) }
    return when {
        reasons.isEmpty() -> null
        ready.isNotEmpty() -> resources.getString(R.string.guests_stay, labels.list(reasons))
        checking > 0 -> resources.getString(R.string.guests_accept_checking)
        else -> resources.getString(R.string.guests_accept_unreadable)
    }
}

internal fun GuestOutcome.text(
    resources: Resources,
    labels: Labels,
): String =
    when (this) {
        is GuestOutcome.Done -> {
            val count = ids.size
            when (decision) {
                GuestDecision.ACCEPT -> {
                    if (albums.isEmpty()) {
                        labels.count(R.plurals.guests_accepted_library, count)
                    } else {
                        labels.count(R.plurals.guests_accepted, count, labels.list(albums))
                    }
                }

                GuestDecision.REFUSE -> {
                    labels.count(R.plurals.guests_refused_count, count)
                }

                GuestDecision.RESTORE -> {
                    labels.count(R.plurals.guests_restored, count)
                }

                GuestDecision.DELETE -> {
                    labels.count(R.plurals.guests_deleted, count)
                }
            }
        }

        is GuestOutcome.Failed -> {
            val code = (failure as? ApiException.Refused)?.code
            when {
                failure is ApiException.Unreachable -> {
                    resources.getString(if (isKnown) R.string.guests_answer_lost else R.string.guests_unreachable)
                }

                code == "guest_file_not_found" -> {
                    resources.getString(R.string.guests_decided_before)
                }

                code == "guest_files_not_ready" -> {
                    resources.getString(R.string.guests_not_ready)
                }

                else -> {
                    failure.text(resources)
                }
            }
        }
    }
