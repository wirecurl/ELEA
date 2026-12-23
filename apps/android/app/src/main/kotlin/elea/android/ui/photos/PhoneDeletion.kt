package elea.android.ui.photos

import android.app.Activity
import android.content.ContentResolver
import android.content.IntentSender
import android.os.Build
import android.provider.MediaStore
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.ChecksSdkIntAtLeast
import androidx.annotation.RequiresApi
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.media.MediaStoreIndex
import elea.store.Library
import elea.store.PhoneFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Deletes what is only on the phone, which nothing but Android's own question to the user makes happen. With a photo go
 * its RAW and clip and every copy of it, or it would come up again.
 */
@Stable
internal class PhoneDeletion(
    private val resolver: ContentResolver,
    private val library: Library,
) {
    /** What the user is asked about first, since only this app knows that there is no other copy. */
    var asked: LongArray? by mutableStateOf(null)

    /** Android's question to show next. */
    var question: IntentSender? by mutableStateOf(null)
        private set

    private var left = emptyList<PhoneFile>()

    suspend fun start(keys: LongArray) {
        if (!isPossible) return
        left = library.phone.filesOf(keys)
        next()
    }

    suspend fun answered(agreed: Boolean) {
        if (agreed && isPossible) next() else left = emptyList()
    }

    fun shown() {
        question = null
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private suspend fun next() {
        if (left.isEmpty()) return
        val uris = left.take(MOST).map { MediaStoreIndex.uriOf(it.media, it.kind) }
        left = left.drop(MOST)
        question = withContext(Dispatchers.IO) { MediaStore.createTrashRequest(resolver, uris, true).intentSender }
    }

    companion object {
        /**
         * Android 10 has no trash, and when an app may delete a file because the user said so, it only forgets the file
         * and leaves it where it is.
         */
        @ChecksSdkIntAtLeast(api = Build.VERSION_CODES.R)
        val isPossible = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R

        /** Android refuses more in one question. */
        private const val MOST = 2000
    }
}

@Composable
internal fun rememberPhoneDeletion(library: Library): PhoneDeletion {
    val resolver = LocalContext.current.applicationContext.contentResolver
    return retain(library) { PhoneDeletion(resolver, library) }
}

/** Asks what [deletion] has to ask: first the app itself, then Android. */
@Composable
internal fun PhoneDeletionDialog(
    deletion: PhoneDeletion,
    labels: Labels,
) {
    val scope = rememberCoroutineScope()
    val launcher =
        rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) {
            scope.launch { deletion.answered(it.resultCode == Activity.RESULT_OK) }
        }
    val question = deletion.question
    LaunchedEffect(question) {
        if (question == null) return@LaunchedEffect
        launcher.launch(IntentSenderRequest.Builder(question).build())
        deletion.shown()
    }
    val keys = deletion.asked ?: return
    AlertDialog(
        onDismissRequest = { deletion.asked = null },
        title = { Text(labels.count(R.plurals.delete_from_phone_title, keys.size)) },
        text = { Text(pluralStringResource(R.plurals.delete_from_phone_only_copy, keys.size)) },
        confirmButton = {
            TextButton({
                deletion.asked = null
                scope.launch { deletion.start(keys) }
            }) { Text(stringResource(R.string.delete_from_phone_confirm)) }
        },
        dismissButton = { TextButton({ deletion.asked = null }) { Text(stringResource(R.string.cancel)) } },
    )
}
