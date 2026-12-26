package elea.android.ui.collections

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.ui.photos.Labels
import elea.core.ApiException
import elea.store.Library
import elea.store.Looked
import elea.store.PhotoCollection
import elea.store.Recognition
import elea.store.RecognitionState
import elea.store.Scope
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.seconds

/** What the server says of how far it is with recognising what photos show. */
internal sealed interface Progress {
    /** [recognition] is null from a server that recognises nothing. */
    data class Told(
        val recognition: Recognition?,
    ) : Progress {
        /** Whether more may be found among the photos it has not looked at. */
        val isUnfinished: Boolean
            get() = recognition != null && (recognition.contents.isUnfinished || recognition.qrCodes.isUnfinished)
    }

    data class Untold(
        val isOffline: Boolean,
    ) : Progress
}

/** What stands in place of the photos of a collection that has none. */
internal enum class Blank {
    /** The phone is still fetching what belongs there. */
    FETCHING,

    /** The server has yet to say whether it looked at all photos. */
    ASKING,

    /** More may be found. */
    SO_FAR,
    EMPTY,
}

/** Says that a [collection] is empty only once that is certain: everything is here and every photo was looked at. */
internal fun blankOf(
    collection: PhotoCollection,
    hasEverything: Boolean?,
    progress: Progress?,
): Blank =
    when {
        !collection.isRecognised -> Blank.EMPTY
        hasEverything == false -> Blank.FETCHING
        hasEverything == null || progress == null -> Blank.ASKING
        progress is Progress.Told && progress.recognition?.of(collection)?.isUnfinished != true -> Blank.EMPTY
        else -> Blank.SO_FAR
    }

private val ASK_AGAIN = 30.seconds

/** Asks the [library] how far recognising is while the page is seen, until it is done; null before it answered. */
@Composable
internal fun rememberProgress(
    library: Library,
    scope: Scope,
    online: Boolean,
    isWanted: Boolean = true,
): Progress? {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var progress by remember(library, scope) { mutableStateOf<Progress?>(null) }
    LaunchedEffect(library, scope, online, isWanted, lifecycle) {
        if (!isWanted) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                try {
                    val told = Progress.Told(library.recognition(scope))
                    progress = told
                    if (!told.isUnfinished) break
                } catch (failure: ApiException) {
                    // What it said before still tells more.
                    if (progress !is Progress.Told) progress = Progress.Untold(failure is ApiException.Unreachable)
                }
                delay(ASK_AGAIN)
            }
        }
    }
    return progress
}

@get:StringRes
private val RecognitionState.note: Int?
    get() =
        when (this) {
            RecognitionState.OFF -> R.string.recognition_off
            RecognitionState.MODEL_MISSING -> R.string.recognition_model_missing
            RecognitionState.UNAVAILABLE -> R.string.recognition_unavailable
            RecognitionState.WORKING -> R.string.recognition_working
            RecognitionState.COMPLETE -> null
        }

/** Why there may be more than is shown, or will be nothing new; null once every photo was looked at. */
@Composable
private fun Looked.note(labels: Labels): String? =
    state.note?.let { stringResource(it, labels.number(photos.read), labels.number(photos.total)) }

/** The same for all that is recognised: once where it is the same for all, and else with what it is about. */
@Composable
internal fun Progress?.notes(labels: Labels): List<String> =
    when (this) {
        null -> {
            emptyList()
        }

        is Progress.Untold -> {
            listOfNotNull(untold.takeUnless { isOffline })
        }

        is Progress.Told -> {
            val ofContents = recognition?.contents?.note(labels)
            val ofCodes = recognition?.qrCodes?.note(labels)
            if (ofContents == ofCodes) {
                listOfNotNull(ofContents)
            } else {
                listOfNotNull(
                    ofContents?.let { stringResource(R.string.recognition_of_contents, it) },
                    ofCodes?.let { stringResource(R.string.recognition_of_codes, it) },
                )
            }
        }
    }

/** The same for one [collection]. That the phone is offline it says itself already. */
@Composable
internal fun Progress?.noteOf(
    collection: PhotoCollection,
    labels: Labels,
): String? =
    when (this) {
        null -> null
        is Progress.Untold -> untold.takeIf { collection.isRecognised && !isOffline }
        is Progress.Told -> recognition?.of(collection)?.note(labels)
    }

private val untold: String
    @Composable get() = stringResource(R.string.recognition_unknown)
