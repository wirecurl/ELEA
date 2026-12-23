package elea.android.ui.backup

import android.content.Context
import android.text.format.DateFormat
import android.text.format.DateUtils
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.problemText
import elea.backup.BackupSettings
import elea.backup.BackupStatus
import elea.backup.Waiting
import elea.core.Problem
import elea.media.CAMERA_FOLDER
import java.util.Date

/** How the backup is doing, in a few words. */
@StringRes
internal fun headline(
    status: BackupStatus,
    settings: BackupSettings,
): Int = status.waiting?.label ?: restingHeadline(status, settings)

internal val Waiting.label: Int
    @StringRes
    get() =
        when (this) {
            Waiting.SIGNED_OUT -> R.string.backup_waiting_signed_out
            Waiting.MEDIA_ACCESS -> R.string.backup_waiting_media
            Waiting.LOCATION_ACCESS -> R.string.backup_waiting_location
            Waiting.LOCAL_NETWORK -> R.string.backup_waiting_local_network
            Waiting.NETWORK -> R.string.backup_waiting_network
            Waiting.WIFI -> R.string.backup_waiting_wifi
            Waiting.ROAMING -> R.string.backup_waiting_roaming
            Waiting.CHARGING -> R.string.backup_waiting_charging
            Waiting.BATTERY_SAVER -> R.string.backup_waiting_battery_saver
            Waiting.SERVER -> R.string.backup_waiting_server
            Waiting.TURN -> R.string.backup_waiting_turn
        }

@StringRes
private fun restingHeadline(
    status: BackupStatus,
    settings: BackupSettings,
): Int =
    when {
        status.running && status.transfer == null -> R.string.backup_status_checking
        status.running -> R.string.backup_status_running
        settings.folders.isEmpty() -> R.string.backup_folders_none
        status.failed > 0 -> R.string.backup_status_done_except
        status.photosBackedUp + status.videosBackedUp == 0 -> R.string.backup_status_empty
        !status.access.all -> R.string.backup_status_done_selected
        else -> R.string.backup_status_done
    }

@Composable
internal fun explanation(status: BackupStatus): String? =
    when (status.waiting) {
        Waiting.SIGNED_OUT -> {
            stringResource(R.string.backup_waiting_signed_out_text)
        }

        Waiting.LOCATION_ACCESS -> {
            stringResource(R.string.backup_waiting_location_text)
        }

        Waiting.LOCAL_NETWORK -> {
            problemText(Problem.LocalNetworkDenied)
        }

        Waiting.SERVER -> {
            val time = DateFormat.getTimeFormat(LocalContext.current).format(Date(status.retryMillis))
            stringResource(R.string.backup_waiting_server_text, time)
        }

        Waiting.TURN -> {
            stringResource(R.string.backup_waiting_turn_text)
        }

        else -> {
            null
        }
    }

@Composable
internal fun counted(
    photos: Int,
    videos: Int,
): String {
    val photosText = pluralStringResource(R.plurals.backup_photos, photos, photos)
    val videosText = pluralStringResource(R.plurals.backup_videos, videos, videos)
    return when {
        videos == 0 -> photosText
        photos == 0 -> videosText
        else -> stringResource(R.string.backup_both, photosText, videosText)
    }
}

@Composable
internal fun folderNames(folders: Set<String>): String =
    if (folders.isEmpty()) {
        stringResource(R.string.backup_folders_none)
    } else {
        folders.sortedBy { it != CAMERA_FOLDER }.map { folderName(it) }.joinToString()
    }

@Composable
internal fun folderName(path: String): String =
    if (path ==
        CAMERA_FOLDER
    ) {
        stringResource(R.string.backup_folders_camera)
    } else {
        path.trim('/').substringAfterLast('/')
    }

/** The time today, the date before: unlike the time since, it stays right while the page is open. */
internal fun moment(
    context: Context,
    millis: Long,
): String = DateUtils.getRelativeTimeSpanString(context, millis, true).toString()

/** Why a file was not uploaded, by the [code] the server or the backup gave. */
@Composable
internal fun reason(code: String): String =
    when (code) {
        "payload_too_large", "http_413" -> stringResource(R.string.backup_failed_too_large)
        "unsupported_media" -> stringResource(R.string.backup_failed_unsupported)
        "deleted" -> stringResource(R.string.backup_failed_deleted)
        "unreadable" -> stringResource(R.string.receive_failed_unreadable)
        "not_a_member", "shared_library_not_found" -> stringResource(R.string.receive_failed_no_member)
        else -> stringResource(R.string.backup_failed_other, code)
    }
