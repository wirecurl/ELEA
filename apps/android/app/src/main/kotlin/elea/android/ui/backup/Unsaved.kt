package elea.android.ui.backup

import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.backup.BackedFile
import elea.backup.Backup
import elea.backup.BackupSettings
import elea.backup.BackupStatus
import elea.backup.FailedFile
import elea.backup.FileState
import elea.backup.Waiting
import elea.media.MediaKey
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.transformLatest
import kotlin.time.Duration.Companion.seconds

/** The backup of this phone, for what says of single files why they are not on the server. */
internal val LocalBackup = staticCompositionLocalOf<Backup> { error("only for who is signed in") }

/** Why a file is only on the phone. */
internal sealed interface Unsaved {
    data object Off : Unsaved

    data class Refused(
        val code: String,
    ) : Unsaved

    data object Sending : Unsaved

    /** The server took it, but the library does not have it. */
    data object Gone : Unsaved

    data class Held(
        val by: Waiting,
    ) : Unsaved
}

/** Why the server does not have the file with the key [key], of which the backup knows [file]; null without a reason. */
internal fun unsaved(
    key: MediaKey,
    file: BackedFile?,
    failed: List<FailedFile>,
    status: BackupStatus,
    settings: BackupSettings,
): Unsaved? {
    val refused = failed.find { it.key == key }
    val waiting = status.waiting
    return when {
        file?.state == FileState.BACKED_UP -> Unsaved.Gone
        !settings.on -> Unsaved.Off
        refused != null -> Unsaved.Refused(refused.reason)
        status.transfer?.key == key -> Unsaved.Sending
        waiting != null -> Unsaved.Held(waiting)
        else -> null
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
private fun Backup.unsaved(key: MediaKey): Flow<Unsaved?> =
    combine(file(key), failed, status, settings) { file, failed, status, settings ->
        unsaved(key, file, failed, status, settings)
    }.distinctUntilChanged().transformLatest {
        // Between the upload and its arrival in the library this is no news.
        if (it == Unsaved.Gone) delay(ARRIVES)
        emit(it)
    }

/** How long a file may take from the end of its upload into the library before something is said. */
private val ARRIVES = 10.seconds

/** Says that the file [key] is not backed up yet, and why. */
@Composable
internal fun unsavedText(
    backup: Backup,
    key: MediaKey,
): String {
    val why by remember(backup, key) { backup.unsaved(key) }.collectAsState(null)
    val reason =
        when (val it = why) {
            Unsaved.Off -> stringResource(R.string.unsaved_off)
            is Unsaved.Refused -> reason(it.code)
            Unsaved.Sending -> stringResource(R.string.unsaved_sending)
            Unsaved.Gone -> return stringResource(R.string.unsaved_gone)
            is Unsaved.Held -> stringResource(it.by.label)
            null -> null
        }
    return listOfNotNull(stringResource(R.string.unsaved), reason).joinToString(" · ")
}
