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
import elea.core.Mask
import elea.core.MaskKind
import elea.core.Subject
import elea.core.SubjectKind
import elea.core.subjectOf
import elea.store.FINDS_PERSONS
import elea.store.FINDS_SKY
import elea.store.FINDS_SUBJECTS
import elea.store.Library
import elea.store.PERSONS_SINCE
import elea.store.SKY_SINCE
import elea.store.SUBJECTS_SINCE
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

/** Why no subject, no sky or no persons were found, which asking again may change if it [passes]. */
internal enum class SubjectProblem(
    @StringRes private val ofSubject: Int,
    @StringRes private val ofSky: Int = ofSubject,
    @StringRes private val ofPersons: Int = ofSubject,
    val passes: Boolean = false,
) {
    /** The photo has no clear one. */
    NONE(R.string.edit_subject_none, R.string.edit_sky_none, R.string.edit_persons_none),

    /** There is one person only, whom the subject is as well. */
    ALONE(R.string.edit_persons_one),
    DISABLED(R.string.edit_subject_disabled, R.string.edit_sky_disabled, R.string.edit_persons_disabled),
    NO_MODEL(
        R.string.edit_subject_no_model,
        R.string.edit_sky_no_model,
        R.string.edit_persons_no_model,
        passes = true,
    ),
    BUSY(R.string.edit_subject_busy, R.string.edit_sky_busy, R.string.edit_persons_busy, passes = true),
    NOT_READY(R.string.edit_subject_not_ready, passes = true),

    /** Trying again right away would find as little of it. */
    NO_MEMORY(R.string.edit_subject_no_memory, R.string.edit_sky_no_memory, R.string.edit_persons_no_memory),
    AWAY(R.string.problem_originals_away, passes = true),
    OFFLINE(R.string.household_offline, passes = true),
    FAILED(R.string.edit_subject_failed, R.string.edit_sky_failed, R.string.edit_persons_failed, passes = true),
    ;

    @StringRes
    fun textOf(kind: SubjectKind): Int =
        when (kind) {
            SubjectKind.SUBJECT -> ofSubject
            SubjectKind.SKY -> ofSky
            SubjectKind.PERSON, SubjectKind.EVERYONE -> ofPersons
        }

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
 * Has the server find the subject of one photo, its sky or its persons, one of whom the user then chooses, for a mask
 * or for a further shape of the chosen one. It outlasts a rotation, but not the editor. What comes back too late for
 * what it was for is dropped.
 */
@Stable
internal class SubjectSearch(
    /** Names the map of what is of this kind; null when the photo has no clear one. */
    private val find: suspend (SubjectKind) -> String?,
    private val findPersons: suspend () -> List<FoundPerson>,
    /** Hears that the server does not find what it was said to. */
    private val onGone: suspend () -> Unit,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    /** What is to come of it: a mask of this [kind], or for a [joining] a further shape of the mask at [index]. */
    data class Wanted(
        val kind: MaskKind,
        val finds: SubjectKind,
        val joining: Joining?,
        val index: Int,
        /** How many masks there were when it was asked for. */
        val count: Int,
    )

    /** Why there is no such mask. */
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

    /** The persons of the photo, one of whom is to be chosen for what is [wanted]. */
    class Choice(
        val wanted: Wanted,
        val persons: List<FoundPerson>,
    )

    private sealed interface Found {
        val wanted: Wanted
    }

    private class FoundOne(
        override val wanted: Wanted,
        val subject: Subject,
    ) : Found

    private class FoundPersons(
        override val wanted: Wanted,
        val persons: List<FoundPerson>,
    ) : Found

    private var wanted: Wanted? by mutableStateOf(null)
    private var found: Found? by mutableStateOf(null)
    private var asking: Job? = null

    var notice: Notice? by mutableStateOf(null)
        private set

    var choice: Choice? by mutableStateOf(null)
        private set

    /** What was added last, for those who do not see it. */
    var added: MaskKind? by mutableStateOf(null)
        private set

    /** What is looked for; null for nothing. */
    val searching: SubjectKind? get() = wanted?.finds
    val isSearching: Boolean get() = wanted != null

    /** Whether the last step of the user is to be taken back by giving up. */
    val isOpen: Boolean get() = isSearching || choice != null

    /**
     * Whether it is for a mask that is there already, which looks different without it. Of which person that is to be
     * nobody said yet.
     */
    val isAwaited: Boolean get() = wanted?.let { it.joining != null && it.finds != SubjectKind.PERSON } == true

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

    /** Adds a mask of a [kind] that the server finds to those of [tool], at once if it is found already. */
    fun add(
        tool: MaskTool,
        kind: MaskKind,
        joining: Joining? = null,
    ) {
        val finds = requireNotNull(kind.finds) { "this one is made by hand" }
        add(tool, Wanted(kind, finds, joining, tool.index, tool.count))
    }

    private fun add(
        tool: MaskTool,
        wanted: Wanted,
    ) {
        drop()
        val known = tool.subjectOf(wanted.finds, wanted.joining != null)
        if (known != null) return end(tool, wanted, known)
        this.wanted = wanted
        asking =
            work.launch {
                try {
                    if (wanted.finds == SubjectKind.PERSON) {
                        val persons = ask(findPersons)
                        when (persons.size) {
                            0 -> fail(wanted, SubjectProblem.NONE)
                            1 -> fail(wanted, SubjectProblem.ALONE)
                            else -> found = FoundPersons(wanted, persons)
                        }
                    } else {
                        val map = ask { find(wanted.finds) }
                        if (map == null) {
                            fail(wanted, SubjectProblem.NONE)
                        } else {
                            found = FoundOne(wanted, Subject(map, wanted.finds))
                        }
                    }
                } catch (e: ApiException) {
                    val problem = SubjectProblem.of(e)
                    fail(wanted, problem)
                    if (problem == SubjectProblem.DISABLED || problem == SubjectProblem.NO_MODEL) onGone()
                }
            }
    }

    /**
     * Asks again when the connection broke while nobody saw the app, for which Android cuts it off, and at most once for
     * each time that the user comes back. The server does not begin anew what it is at.
     */
    private suspend fun <T> ask(find: suspend () -> T): T {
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
        return isOpen.also {
            wanted = null
            choice = null
        }
    }

    /** Gives up who is looked for or to be chosen, which only the masks show. */
    fun dropPersons() {
        if (searching == SubjectKind.PERSON || choice != null) drop()
    }

    /** Goes on with one of those to choose from. */
    fun choose(
        tool: MaskTool,
        person: FoundPerson,
    ) {
        val choice = choice ?: return
        this.choice = null
        end(tool, choice.wanted, person.subject)
    }

    /** Hands what is found to [tool] as soon as nothing [isHeld], until it is cancelled. */
    suspend fun follow(
        tool: MaskTool,
        isHeld: () -> Boolean,
    ) = snapshotFlow { found?.takeUnless { isLost(it.wanted, tool) } }.collectLatest { found ->
        if (found == null) return@collectLatest
        // It would end what a finger is doing.
        onceLetGo(isHeld) { if (this.found == found && !isLost(found.wanted, tool)) end(tool, found) }
    }

    /** Drops what is for a mask that is no longer the chosen one of [tool], until it is cancelled. */
    suspend fun watch(tool: MaskTool) =
        snapshotFlow {
            val last = wanted ?: choice?.wanted ?: (notice as? Notice.Problem)?.wanted
            last != null && isLost(last, tool)
        }.collectLatest { if (it) drop() }

    private fun isLost(
        wanted: Wanted,
        tool: MaskTool,
    ) = wanted.joining != null && (wanted.index != tool.index || wanted.count != tool.count)

    private fun end(
        tool: MaskTool,
        found: Found,
    ) {
        this.found = null
        wanted = null
        when (found) {
            is FoundPersons -> {
                choice = Choice(found.wanted, found.persons)
            }

            // Another one may have come of an undo or a version meanwhile.
            is FoundOne -> {
                val (finds, joins) = found.wanted.run { finds to (joining != null) }
                end(tool, found.wanted, tool.subjectOf(finds, joins) ?: found.subject)
            }
        }
    }

    private fun end(
        tool: MaskTool,
        wanted: Wanted,
        subject: Subject,
    ) {
        val kind = wanted.kind
        val full = tool.addSubject(subject, kind.isAround, wanted.joining)
        if (full == null) {
            added = kind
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

/** The [search] in a photo as the editor offers it, where the server draws what comes of it. */
@Immutable
internal class SubjectOffer(
    val search: SubjectSearch,
    /** Whether each can be asked for. Where it cannot, that is worth a word to who can turn it on. */
    val kinds: Map<SubjectKind, Boolean>,
)

/**
 * What there is to offer with a server that draws and finds so much, in a photo whose [masks] may be of something
 * already. What is missing is told an [admin][isAdmin] only, and of the sky and of persons not while the server finds
 * nothing at all, as one switch turns on all of it.
 */
internal fun offeredBy(
    editing: Int,
    finding: Int,
    masks: List<Mask>,
    isAdmin: Boolean,
): Map<SubjectKind, Boolean> =
    buildMap {
        fun offer(
            kind: SubjectKind,
            isFound: Boolean,
            isTold: Boolean,
        ) {
            val isOn = isFound || masks.subjectOf(kind) != null
            if (isOn || isTold) put(kind, isOn)
        }
        if (editing >= SUBJECTS_SINCE) offer(SubjectKind.SUBJECT, finding >= FINDS_SUBJECTS, isAdmin)
        if (editing >= SKY_SINCE) {
            offer(SubjectKind.SKY, finding >= FINDS_SKY, isAdmin && finding >= FINDS_SUBJECTS)
        }
        if (editing >= PERSONS_SINCE) {
            offer(SubjectKind.PERSON, finding >= FINDS_PERSONS, isAdmin && finding >= FINDS_SUBJECTS)
        }
    }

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
                find = { kind -> library.subjectMaps.find(key, kind)?.also { library.subjectMaps.map(key, it) } },
                findPersons = { personsOf(library, key) },
                onGone = { unlessRefused { library.serverFinding.refresh() } },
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
