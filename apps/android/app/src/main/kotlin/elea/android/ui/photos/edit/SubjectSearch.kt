package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.lifecycle.compose.LifecycleStartEffect
import elea.android.R
import elea.core.ApiException
import elea.core.Full
import elea.core.Joining
import elea.core.MaskKind
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** Why no subject was found, which asking again may change if it [passes]. */
internal enum class SubjectProblem(
    @StringRes val text: Int,
    val passes: Boolean = false,
) {
    /** The photo has no clear one. */
    NONE(R.string.edit_subject_none),
    DISABLED(R.string.edit_subject_disabled),
    NO_MODEL(R.string.edit_subject_no_model, passes = true),
    BUSY(R.string.edit_subject_busy, passes = true),
    NOT_READY(R.string.edit_subject_not_ready, passes = true),

    /** Trying again right away would find as little of it. */
    NO_MEMORY(R.string.edit_subject_no_memory),
    AWAY(R.string.problem_originals_away, passes = true),
    OFFLINE(R.string.household_offline, passes = true),
    FAILED(R.string.edit_subject_failed, passes = true),
    ;

    companion object {
        fun of(failure: ApiException): SubjectProblem =
            when (failure) {
                is ApiException.Unreachable -> {
                    OFFLINE
                }

                is ApiException.Refused -> {
                    when (failure.code) {
                        "subjects_disabled" -> DISABLED
                        "model_not_ready" -> NO_MODEL
                        "too_many_subjects" -> BUSY
                        "not_ready" -> NOT_READY
                        "not_enough_memory" -> NO_MEMORY
                        "originals_unavailable" -> AWAY
                        else -> FAILED
                    }
                }

                is ApiException.Unexpected -> {
                    FAILED
                }
            }
    }
}

/**
 * Has the server find the subject of one photo, for a mask or for a further shape of the chosen one. It outlasts a
 * rotation, but not the editor. What comes back too late for what it was for is dropped.
 */
@Stable
internal class SubjectSearch(
    /** Names the map of the subject; null when the photo has no clear one. */
    private val find: suspend () -> String?,
    /** Hears that the server does not find any more. */
    private val onDisabled: suspend () -> Unit,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    /** What a subject is to become: a mask of its own, or for a [joining] a further shape of the mask at [index]. */
    data class Wanted(
        val isBackground: Boolean,
        val joining: Joining?,
        val index: Int,
        /** How many masks there were when it was asked for. */
        val count: Int,
    )

    /** Why there is no mask of the subject. */
    sealed interface Notice {
        data class Problem(
            val what: SubjectProblem,
            /** What asking again would be for. */
            val wanted: Wanted,
        ) : Notice

        /** It was found, but the photo takes no more. */
        data class NoRoom(
            val full: Full,
        ) : Notice
    }

    private data class Found(
        val wanted: Wanted,
        val map: String,
    )

    private var wanted: Wanted? by mutableStateOf(null)
    private var found: Found? by mutableStateOf(null)
    private var asking: Job? = null

    var notice: Notice? by mutableStateOf(null)
        private set

    /** What was added last, for those who do not see it. */
    var added: MaskKind? by mutableStateOf(null)
        private set

    val isSearching: Boolean get() = wanted != null

    /** Whether it is for a mask that is there already, which looks different without it. */
    val isAwaited: Boolean get() = wanted?.joining != null

    private var isSeen = true

    /** How often the user came back to the app. */
    private val returns = MutableStateFlow(0)

    fun show() {
        isSeen = true
        returns.value += 1
    }

    fun hide() {
        isSeen = false
    }

    /** Adds the subject or the background to the masks of [tool], at once if they have one of the subject already. */
    fun add(
        tool: MaskTool,
        isBackground: Boolean,
        joining: Joining? = null,
    ) = add(tool, Wanted(isBackground, joining, tool.index, tool.count))

    private fun add(
        tool: MaskTool,
        wanted: Wanted,
    ) {
        drop()
        val known = tool.subject
        if (known != null) return end(tool, Found(wanted, known))
        this.wanted = wanted
        asking =
            work.launch {
                try {
                    val map = ask()
                    if (map == null) fail(wanted, SubjectProblem.NONE) else found = Found(wanted, map)
                } catch (e: ApiException) {
                    val problem = SubjectProblem.of(e)
                    fail(wanted, problem)
                    if (problem == SubjectProblem.DISABLED) onDisabled()
                }
            }
    }

    /**
     * Asks again when the connection broke while nobody saw the app, for which Android cuts it off, and at most once for
     * each time that the user comes back. The server takes up where it is.
     */
    private suspend fun ask(): String? {
        while (true) {
            val before = returns.value
            try {
                return find()
            } catch (e: ApiException.Unreachable) {
                if (isSeen && returns.value == before) throw e
                returns.first { it > before }
            }
        }
    }

    private fun fail(
        wanted: Wanted,
        problem: SubjectProblem,
    ) {
        this.wanted = null
        notice = Notice.Problem(problem, wanted)
    }

    /** Looks once more for what a [notice] tells of. */
    fun retry(tool: MaskTool) {
        (notice as? Notice.Problem)?.let { add(tool, it.wanted) }
    }

    /** Says nothing of what was. */
    fun hush() {
        notice = null
        added = null
    }

    /** What was added was told. */
    fun forgetAdded() {
        added = null
    }

    /** Says no longer why there is none, as the user went on without it. */
    fun goOn() {
        notice = null
    }

    /** Gives up what is looked for. Says whether there was something. */
    fun drop(): Boolean {
        hush()
        asking?.cancel()
        found = null
        return (wanted != null).also { wanted = null }
    }

    /** Hands what is found to [tool] as soon as nothing [isHeld], until it is cancelled. */
    suspend fun follow(
        tool: MaskTool,
        isHeld: () -> Boolean,
    ) = snapshotFlow { found?.takeUnless { isLost(it.wanted, tool) } }.collectLatest { found ->
        // It would end what a finger is doing.
        if (found !=
            null
        ) {
            onceLetGo(isHeld) { if (this.found == found && !isLost(found.wanted, tool)) end(tool, found) }
        }
    }

    /** Drops what is for a mask that is no longer the chosen one of [tool], until it is cancelled. */
    suspend fun watch(tool: MaskTool) =
        snapshotFlow { (wanted ?: (notice as? Notice.Problem)?.wanted)?.let { isLost(it, tool) } == true }
            .collectLatest { if (it) drop() }

    private fun isLost(
        wanted: Wanted,
        tool: MaskTool,
    ) = wanted.joining != null && (wanted.index != tool.index || wanted.count != tool.count)

    private fun end(
        tool: MaskTool,
        found: Found,
    ) {
        val (isBackground, joining) = found.wanted
        this.found = null
        wanted = null
        // Another one may have come of an undo or a version meanwhile.
        val full = tool.addSubject(tool.subject ?: found.map, isBackground, joining)
        if (full == null) {
            added = if (isBackground) MaskKind.BACKGROUND else MaskKind.SUBJECT
        } else {
            notice = Notice.NoRoom(full)
        }
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

/** Whether the user can turn on what the server finds. */
internal val LocalIsAdmin = staticCompositionLocalOf { false }

/** The [search] for the subject of a photo as the editor offers it, where the server draws what comes of it. */
@Immutable
internal class SubjectOffer(
    val search: SubjectSearch,
    /** Whether it can be asked for. Where it cannot, that is worth a word to who can turn it on. */
    val isOn: Boolean,
)

/** For the photo with this [key], whose masks in [state] the [tool] changes. */
@Composable
internal fun rememberSubjectSearch(
    library: Library,
    key: Long,
    state: EditorState,
    tool: MaskTool,
    isHeld: () -> Boolean,
): SubjectSearch {
    val search =
        retain(library, key) {
            SubjectSearch(
                // The map comes first: a mask without it could not be drawn.
                find = { library.subjectMaps.find(key)?.also { library.subjectMaps.map(key, it) } },
                onDisabled = { unlessRefused { library.serverFinding.refresh() } },
            )
        }
    LifecycleStartEffect(search) {
        search.show()
        onStopOrDispose { search.hide() }
    }
    LaunchedEffect(search, tool) { search.follow(tool, isHeld) }
    LaunchedEffect(search, tool) { search.watch(tool) }
    LaunchedEffect(search, state) { snapshotFlow { state.trail }.drop(1).collect { search.goOn() } }
    return search
}
