package elea.android.ui.corrections

import android.content.res.Resources
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalResources
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.ui.collections.label
import elea.android.ui.photos.Labels
import elea.android.ui.places.MapState
import elea.core.ApiException
import elea.store.ContentUndo
import elea.store.Coordinates
import elea.store.Correction
import elea.store.CorrectionUndo
import elea.store.KnownPlace
import elea.store.Library
import elea.store.Moment
import elea.store.PhotoCollection
import elea.store.PhotoContent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

/** What the user is asked about the photos with these [keys], and what they have said so far. */
@Stable
internal sealed class CorrectionQuestion(
    val keys: LongArray,
) {
    class Time(
        keys: LongArray,
    ) : CorrectionQuestion(keys) {
        /** When the photos were taken; null until that is read. */
        var moments: List<Moment?>? by mutableStateOf(null)
            private set

        /** Null as long as the [moments] are. */
        var draft: TimeDraft? by mutableStateOf(null)

        fun begin(moments: List<Moment?>) {
            this.moments = moments
            draft = draftOf(moments)
        }
    }

    class Location(
        keys: LongArray,
    ) : CorrectionQuestion(keys) {
        val name = TextFieldState()
        val map = MapState()
        var pin: Pin? by mutableStateOf(null)
    }

    class Contents(
        val key: Long,
    ) : CorrectionQuestion(longArrayOf(key)) {
        /** What the photo was recognised as; null until that is read. */
        var before: Set<PhotoContent>? by mutableStateOf(null)
            private set

        /** What it is to be. */
        var shown: Set<PhotoContent> by mutableStateOf(emptySet())

        fun begin(contents: Set<PhotoContent>) {
            before = contents
            shown = contents
        }
    }
}

/** Where the user says that photos were taken. */
internal data class Pin(
    val at: Coordinates,
    /** The place they chose by its name. */
    val place: KnownPlace? = null,
)

/** What was corrected. */
internal enum class Corrected {
    TIME,
    LOCATION,
    LOCATION_REMOVED,
    TIME_RESET,
    LOCATION_RESET,
    CONTENTS,
}

/** What came of a correction. */
internal sealed interface CorrectionOutcome {
    class Done(
        val what: Corrected,
        val change: CorrectionMade,
        /** Whether the server did not do the rest. */
        val isPartial: Boolean = false,
    ) : CorrectionOutcome

    /** Photos were said not to show this [content]. */
    class Denied(
        val content: PhotoContent,
        val change: CorrectionMade,
    ) : CorrectionOutcome

    class Failed(
        val failure: ApiException,
    ) : CorrectionOutcome
}

/** A correction that was made to [count] photos, and what takes it back. */
internal class CorrectionMade(
    val count: Int,
    val undo: suspend () -> Unit,
)

/** What of the library corrections need. */
internal interface CorrectionStore {
    /** Null when it changed nothing. */
    suspend fun correct(
        correction: Correction,
        keys: LongArray,
    ): CorrectionMade?

    /** Says that photos do not show [content]; null when none did. */
    suspend fun deny(
        content: PhotoContent,
        keys: LongArray,
    ): CorrectionMade?

    /** Says that a photo [shows] just these; null when it is so already. */
    suspend fun recognise(
        key: Long,
        shows: Set<PhotoContent>,
    ): CorrectionMade?

    /** Goes back to what the files say; what was done may be only a part when the server fails in between. */
    suspend fun reset(
        ofLocation: Boolean,
        keys: LongArray,
    ): Pair<CorrectionMade?, ApiException?>
}

private class LibraryCorrections(
    private val library: Library,
) : CorrectionStore {
    override suspend fun correct(
        correction: Correction,
        keys: LongArray,
    ) = library.correct(correction, keys)?.let(::made)

    override suspend fun deny(
        content: PhotoContent,
        keys: LongArray,
    ) = library.deny(content, keys)?.let(::made)

    override suspend fun recognise(
        key: Long,
        shows: Set<PhotoContent>,
    ) = library.recognise(key, shows)?.let(::made)

    override suspend fun reset(
        ofLocation: Boolean,
        keys: LongArray,
    ): Pair<CorrectionMade?, ApiException?> {
        val outcome = if (ofLocation) library.resetLocations(keys) else library.resetTimes(keys)
        return outcome.undo?.let(::made) to outcome.failure
    }

    private fun made(undo: CorrectionUndo) = CorrectionMade(undo.count) { library.undo(undo) }

    private fun made(undo: ContentUndo) = CorrectionMade(undo.count) { library.undo(undo) }
}

/**
 * What a page corrects about when and where photos were taken and what they show, and the question it asks before that.
 * It outlasts a rotation. Going back to what the files say takes the server; the question stays open until it answers.
 */
@Stable
internal class CorrectionEdits(
    private val store: CorrectionStore,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    var question by mutableStateOf<CorrectionQuestion?>(null)
        private set

    /** Whether the server is being asked. */
    var busy by mutableStateOf(false)
        private set

    /** Why the server did not do what was asked for in the open question. */
    var failure by mutableStateOf<ApiException?>(null)
        private set

    /** Counts what was corrected here, for those who ask the server what it is now. */
    var said by mutableIntStateOf(0)
        private set

    private val told = Channel<CorrectionOutcome>(Channel.UNLIMITED)
    val outcomes = told.receiveAsFlow()

    fun ask(question: CorrectionQuestion) = change(question)

    fun dismiss() = change(null)

    private fun change(to: CorrectionQuestion?) {
        if (busy) return
        question = to
        failure = null
    }

    fun correct(
        correction: Correction,
        keys: LongArray,
    ) {
        if (busy) return
        dismiss()
        val what =
            when (correction) {
                is Correction.Time -> Corrected.TIME
                is Correction.SetLocation -> Corrected.LOCATION
                Correction.RemoveLocation -> Corrected.LOCATION_REMOVED
            }
        tell({ CorrectionOutcome.Done(what, it) }) { store.correct(correction, keys) }
    }

    fun recognise(
        key: Long,
        shows: Set<PhotoContent>,
    ) {
        if (busy) return
        dismiss()
        tell({ CorrectionOutcome.Done(Corrected.CONTENTS, it) }) { store.recognise(key, shows) }
    }

    fun deny(
        content: PhotoContent,
        keys: LongArray,
    ) = tell({ CorrectionOutcome.Denied(content, it) }) { store.deny(content, keys) }

    private fun tell(
        outcomeOf: (CorrectionMade) -> CorrectionOutcome,
        correct: suspend () -> CorrectionMade?,
    ) {
        work.launch {
            val made = correct() ?: return@launch
            said += 1
            told.send(outcomeOf(made))
        }
    }

    fun resetTime(keys: LongArray) = reset(Corrected.TIME_RESET, keys)

    fun resetLocation(keys: LongArray) = reset(Corrected.LOCATION_RESET, keys)

    private fun reset(
        what: Corrected,
        keys: LongArray,
    ) {
        if (busy) return
        busy = true
        failure = null
        work.launch {
            val (made, failed) = store.reset(what == Corrected.LOCATION_RESET, keys)
            when {
                made != null -> {
                    question = null
                    said += 1
                    told.send(CorrectionOutcome.Done(what, made, isPartial = failed != null))
                }

                failed == null -> {
                    question = null
                }

                question == null -> {
                    told.send(CorrectionOutcome.Failed(failed))
                }

                else -> {
                    failure = failed
                }
            }
            busy = false
        }
    }

    fun undo(change: CorrectionMade) {
        work.launch {
            change.undo()
            said += 1
        }
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

@Composable
internal fun rememberCorrectionEdits(library: Library): CorrectionEdits =
    retain(library) { CorrectionEdits(LibraryCorrections(library)) }

/** Why the server did not go back to what the files say. */
internal fun ApiException.correctionText(resources: Resources): String =
    resources.getString(
        when {
            this is ApiException.Unreachable -> R.string.correct_needs_server
            this is ApiException.Refused && code == "asset_trashed" -> R.string.refused_trashed
            this is ApiException.Refused && code == "assets_not_found" -> R.string.refused_gone
            else -> R.string.correct_failed
        },
    )

private fun CorrectionOutcome.Done.text(
    resources: Resources,
    labels: Labels,
): String =
    if (isPartial) {
        labels.count(R.plurals.correct_reset_partly, change.count)
    } else {
        when (what) {
            Corrected.TIME -> labels.count(R.plurals.correct_time_done, change.count)
            Corrected.LOCATION -> labels.count(R.plurals.correct_location_done, change.count)
            Corrected.LOCATION_REMOVED -> labels.count(R.plurals.correct_location_removed, change.count)
            Corrected.TIME_RESET -> resources.getString(R.string.correct_time_reset_done)
            Corrected.LOCATION_RESET -> resources.getString(R.string.correct_location_reset_done)
            Corrected.CONTENTS -> resources.getString(R.string.content_changed)
        }
    }

private fun CorrectionOutcome.Denied.text(
    resources: Resources,
    labels: Labels,
): String {
    val collection = PhotoCollection.entries.first { it.content == content }
    return labels.count(R.plurals.content_removed, change.count, resources.getString(collection.label))
}

/** Tells in [messages] what came of the [edits], and takes one back if the user wants that. */
@Composable
internal fun CorrectionOutcomes(
    edits: CorrectionEdits,
    messages: SnackbarHostState,
    labels: Labels,
    onDone: () -> Unit,
) {
    val resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val done by rememberUpdatedState(onDone)
    LaunchedEffect(edits, messages, resources, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            // The next one takes the place of the one before.
            edits.outcomes.collectLatest {
                val (text, change) =
                    when (it) {
                        is CorrectionOutcome.Failed -> {
                            messages.showSnackbar(it.failure.correctionText(resources))
                            return@collectLatest
                        }

                        is CorrectionOutcome.Done -> {
                            done()
                            it.text(resources, labels) to it.change
                        }

                        // Those are no longer picked, and others may be by now.
                        is CorrectionOutcome.Denied -> {
                            it.text(resources, labels) to it.change
                        }
                    }
                val undo = resources.getString(R.string.undo)
                val answer = messages.showSnackbar(text, undo, duration = SnackbarDuration.Long)
                if (answer == SnackbarResult.ActionPerformed) edits.undo(change)
            }
        }
    }
}
