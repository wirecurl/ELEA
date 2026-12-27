package elea.android.ui.photos

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import elea.store.LabelChange
import elea.store.LabelShares
import elea.store.LabelsRestored
import elea.store.Library
import elea.store.isSameKeyword
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

/** What of the library changing the stars and keywords of several photos needs. */
internal interface LabelStore {
    suspend fun shares(keys: LongArray): LabelShares

    /** Null when nothing changed. */
    suspend fun change(
        change: LabelChange,
        keys: LongArray,
    ): LabelsChanged?
}

/** So many photos got other stars or keywords; [undo] is null when it failed. */
internal class LabelsChanged(
    val count: Int,
    val undo: suspend () -> LabelsRestored?,
)

private class LibraryLabels(
    private val library: Library,
) : LabelStore {
    override suspend fun shares(keys: LongArray) = library.labels(keys)

    override suspend fun change(
        change: LabelChange,
        keys: LongArray,
    ) = library.relabel(change, keys)?.let { undo -> LabelsChanged(undo.count) { library.undo(undo) } }
}

/** What photos that have [shares] are to have. What was not touched stays as it is on each. */
internal data class LabelDraft(
    val shares: LabelShares,
    /** So many for all, 0 for none; null leaves them. */
    val stars: Int? = null,
    /** The keywords that all are to have or none, by name. */
    val ticked: Map<String, Boolean> = emptyMap(),
    /** Those no photo has yet. */
    val added: List<String> = emptyList(),
) {
    /** So many as all have, 0 for none; null when they differ. */
    private val common: Int? get() = shares.stars.singleOrNull()?.let { (stars) -> stars ?: 0 }

    /** The stars to show; null while they differ. */
    val shown: Int? get() = stars ?: common

    val names: List<String> get() = shares.keywords.map { it.first } + added

    val change: LabelChange
        get() =
            LabelChange(
                stars.takeIf { it != common },
                add =
                    shares.keywords.filter { (name, count) -> count < shares.photos && ticked[name] == true }.names +
                        added,
                remove = shares.keywords.filter { (name) -> ticked[name] == false }.names,
            )

    /** A tap on what only some have gives it to all, the next takes it away, and one more leaves it to those. */
    fun toggled(name: String): LabelDraft {
        if (name in added) return copy(added = added - name)
        val isPartial = shares.keywords.first { it.first == name }.second < shares.photos
        val next =
            when (ticked[name]) {
                null -> isPartial
                true -> false
                false -> null
            }
        return copy(ticked = if (next == null) ticked - name else ticked + (name to next))
    }

    /** Gives all a keyword, which some may have already. */
    fun with(keyword: String): LabelDraft {
        val known = names.firstOrNull { isSameKeyword(it, keyword) }
        return when (known) {
            null -> copy(added = added + keyword)
            in added -> this
            else -> copy(ticked = ticked + (known to true))
        }
    }
}

private val List<Pair<String, Int>>.names get() = map { it.first }

/** The question what the photos with these [keys] are to have; the draft is null until it is known what they have. */
@Stable
internal class LabelQuestion(
    val keys: LongArray,
) {
    var draft: LabelDraft? by mutableStateOf(null)
}

/** Changes the stars and keywords of several photos and tells of it, with the way back. It outlasts a rotation. */
@Stable
internal class Labellings(
    private val store: LabelStore,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    var question: LabelQuestion? by mutableStateOf(null)
        private set

    private val toldChanged = Channel<LabelsChanged>(Channel.UNLIMITED)
    val changed = toldChanged.receiveAsFlow()

    private val toldRestored = Channel<LabelsRestored>(Channel.UNLIMITED)
    val restored = toldRestored.receiveAsFlow()

    fun ask(keys: LongArray) {
        val asked = LabelQuestion(keys)
        question = asked
        work.launch { asked.draft = LabelDraft(store.shares(keys)) }
    }

    fun dismiss() {
        question = null
    }

    fun confirm() {
        val asked = question ?: return
        val change = asked.draft?.change ?: return
        question = null
        work.launch { store.change(change, asked.keys)?.let { toldChanged.send(it) } }
    }

    fun undo(change: LabelsChanged) {
        work.launch { change.undo()?.let { toldRestored.send(it) } }
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

@Composable
internal fun rememberLabellings(library: Library): Labellings = retain(library) { Labellings(LibraryLabels(library)) }
