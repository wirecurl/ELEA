package elea.android.ui.photos

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import elea.android.ui.space.canFreeSpace
import elea.media.MediaStoreIndex
import elea.store.Change
import elea.store.HiddenCopy
import elea.store.Hiding
import elea.store.HidingFacts
import elea.store.Library
import elea.store.PhoneMedia
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Something that was hidden. */
internal interface Hidden {
    /** How many files of the phone's gallery show it still. */
    val copies: Int

    /** How many of them may be deleted, as far as the server says. */
    suspend fun safe(): Int

    /** Those of the safe ones that may be deleted now, after reading them again. */
    suspend fun deletable(): List<PhoneMedia>

    suspend fun undo()
}

/** What of the library hiding needs. */
internal interface HidingStore {
    suspend fun facts(keys: LongArray): HidingFacts

    /** Takes the photos with these [keys] out of the shared library; false when that is not possible. */
    suspend fun moveHome(keys: LongArray): Boolean

    /** Null when nothing was hidden. */
    suspend fun hide(keys: LongArray): Hidden?
}

private class LibraryHiding(
    private val library: Library,
    private val index: MediaStoreIndex,
) : HidingStore {
    override suspend fun facts(keys: LongArray): HidingFacts = library.hidingFacts(keys)

    override suspend fun moveHome(keys: LongArray): Boolean = library.change(Change.UNSHARE, keys)

    override suspend fun hide(keys: LongArray): Hidden? = library.hide(keys)?.let(::Done)

    private inner class Done(
        private val hiding: Hiding,
    ) : Hidden {
        private var safe = emptyList<HiddenCopy>()
        override val copies: Int get() = hiding.copies.size

        override suspend fun safe(): Int {
            safe = library.hiddenCopies.safe(hiding.copies)
            return safe.size
        }

        override suspend fun deletable() = library.hiddenCopies.deletable(index, safe)

        override suspend fun undo() {
            library.undo(hiding)
        }
    }
}

/** The question before the photos with these [keys] are hidden; what it comes to is null until that is known. */
@Stable
internal class HideQuestion(
    val keys: LongArray,
) {
    var facts: HidingFacts? by mutableStateOf(null)
}

/** The question whether to delete [files] of what was just hidden from the phone's gallery. */
@Stable
internal class CopiesQuestion(
    val files: Int,
) {
    /** They are being read before Android asks. */
    var isChecking by mutableStateOf(false)
        private set

    internal val declined = Job()
    internal val accepted = Job()

    /** Also gives up waiting for what [delete] began. */
    fun keep() {
        declined.complete()
    }

    fun delete() {
        isChecking = true
        accepted.complete()
    }
}

/** What Android is to ask about: whether it may delete these [files]. */
internal class DeletionQuestion(
    val files: List<PhoneMedia>,
) {
    internal val answer = CompletableDeferred<Boolean>()
}

/** So [many] were hidden; [staysOnPhone] when the gallery has files of them that could not be offered for deletion. */
internal class HideMade(
    val many: Int,
    val staysOnPhone: Boolean,
    val undo: suspend () -> Unit,
)

/**
 * Hides photos step by step: asks, hides them, offers to delete what the phone's gallery has of them, has Android ask
 * about that, and only then tells of it, with the way back. It outlasts a rotation.
 */
@Stable
internal class Hidings(
    private val store: HidingStore,
    private val canDelete: Boolean = canFreeSpace,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    var question: HideQuestion? by mutableStateOf(null)
        private set

    var copies: CopiesQuestion? by mutableStateOf(null)
        private set

    /** Null once it was [shown]. */
    var deletion: DeletionQuestion? by mutableStateOf(null)
        private set

    private var shown: DeletionQuestion? = null
    private val told = Channel<HideMade>(Channel.UNLIMITED)
    val made = told.receiveAsFlow()

    /** One question about the gallery at a time. */
    private val turn = Mutex()

    fun ask(keys: LongArray) {
        val asked = HideQuestion(keys)
        question = asked
        work.launch { asked.facts = store.facts(keys) }
    }

    fun dismiss() {
        question = null
    }

    /** Hides what the [question] is about, with [move] after what the user brought into the shared library left it. */
    fun confirm(move: Boolean) {
        val asked = question ?: return
        val facts = asked.facts ?: return
        question = null
        work.launch {
            if (move && !store.moveHome(facts.contributed)) return@launch
            val hidden = store.hide(asked.keys) ?: return@launch
            turn.withLock { told.send(HideMade(asked.keys.size + facts.along, settle(hidden), hidden::undo)) }
        }
    }

    /** Offers to delete what the gallery shows of it; says whether something stays that could not be offered. */
    private suspend fun settle(hidden: Hidden): Boolean {
        if (hidden.copies == 0) return false
        val safe = if (canDelete) hidden.safe() else 0
        if (safe == 0) return true
        val files = readOnceWanted(hidden, CopiesQuestion(safe)) ?: return false
        for (part in files.chunked(ASKED_AT_ONCE)) {
            val asked = DeletionQuestion(part)
            deletion = asked
            if (!asked.answer.await()) return false
        }
        return files.isEmpty()
    }

    /** Null when the user wants to keep the files. */
    private suspend fun readOnceWanted(
        hidden: Hidden,
        offer: CopiesQuestion,
    ): List<PhoneMedia>? {
        copies = offer
        val files =
            coroutineScope {
                val reading =
                    async {
                        offer.accepted.join()
                        hidden.deletable()
                    }
                select {
                    offer.declined.onJoin { null }
                    reading.onAwait { it }
                }.also { reading.cancel() }
            }
        copies = null
        return files
    }

    /** To be called when Android's question is on its way to the user, whose answer comes [later][answered]. */
    fun shown() {
        shown = deletion
        deletion = null
    }

    fun answered(agreed: Boolean) {
        shown?.answer?.complete(agreed)
        shown = null
    }

    fun undo(made: HideMade) {
        work.launch { made.undo() }
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()

    private companion object {
        /** Android refuses more in one question. */
        const val ASKED_AT_ONCE = 2000
    }
}

@Composable
internal fun rememberHidings(library: Library): Hidings {
    val context = LocalContext.current.applicationContext
    return retain(library) { Hidings(LibraryHiding(library, MediaStoreIndex(context))) }
}
