package elea.android.ui.people

import android.content.res.Resources
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalResources
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.ui.photos.Action
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhotoSource
import elea.core.ApiException
import elea.core.Area
import elea.store.Face
import elea.store.FaceChange
import elea.store.Faces
import elea.store.Library
import elea.store.PeopleUndo
import elea.store.Person
import elea.store.PersonChange
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

/** What the user is asked about people before something happens to them. */
internal sealed interface PersonQuestion {
    /** Who the [person] is, whom the [face] shows: another name, or somebody there is already. */
    data class Name(
        val person: Person,
        val face: Face?,
    ) : PersonQuestion

    data class Merge(
        val person: Person,
        val face: Face?,
    ) : PersonQuestion

    data class Cover(
        val person: Person,
        val face: Face?,
    ) : PersonQuestion

    /** Whose the [face] is, if not that of [person]. */
    data class Whose(
        val face: Face,
        val person: Person?,
        val isShared: Boolean,
    ) : PersonQuestion

    /** Whom the user framed at [place] in the photo with the key [photo], as its picture [rendering] shows it. */
    data class Framed(
        val photo: Long,
        val place: Area,
        val rendering: String?,
        val isShared: Boolean,
    ) : PersonQuestion

    /** Whose the [faces] of [person] are instead, in so many [photos]. */
    class Instead(
        val person: Person,
        val faces: Faces,
        val photos: Int,
    ) : PersonQuestion
}

/** What came of saying something about people. */
internal sealed interface PeopleOutcome {
    class Done(
        val text: String,
        val undo: Undo,
        /** Who is another person since then. */
        val merged: String? = null,
    ) : PeopleOutcome

    class Failed(
        val failure: ApiException,
    ) : PeopleOutcome
}

/** Takes something back that was said about people. */
internal typealias Undo = suspend () -> Unit

/** What of the library an edit of people needs, as [Library] has it. */
internal interface PeopleStore {
    suspend fun change(change: PersonChange): Undo?

    suspend fun change(change: FaceChange): Undo?

    suspend fun merge(
        kept: String,
        other: String,
    ): Undo

    suspend fun keepApart(
        person: String,
        other: String,
    ): Undo
}

private class LibraryPeople(
    private val library: Library,
) : PeopleStore {
    override suspend fun change(change: PersonChange) = library.change(change)?.let(::undoing)

    override suspend fun change(change: FaceChange) = library.change(change)?.let(::undoing)

    override suspend fun merge(
        kept: String,
        other: String,
    ) = undoing(library.merge(kept, listOf(other)))

    override suspend fun keepApart(
        person: String,
        other: String,
    ) = undoing(library.keepApart(person, other))

    private fun undoing(undo: PeopleUndo): Undo = { library.undo(undo) }
}

/**
 * What a page says about people, and the question it asks before that. It outlasts a rotation. What only the server can
 * decide goes there one at a time; a question it is the answer to stays open until then, and says why it failed.
 */
@Stable
internal class PeopleEdits(
    private val store: PeopleStore,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    var question by mutableStateOf<PersonQuestion?>(null)
        private set

    /** Whether the server is being asked. */
    var busy by mutableStateOf(false)
        private set

    /** Why the server did not do what the open question was answered with. */
    var failure by mutableStateOf<ApiException?>(null)
        private set

    /** Counts what was said here, for those who ask the server what comes of it. */
    var said by mutableIntStateOf(0)
        private set

    /** Faces and the people they were said here not to show, by their ids: what the server guesses may be older. */
    var denied by mutableStateOf(emptySet<Pair<String, String>>())
        private set

    private val told = Channel<PeopleOutcome>(Channel.UNLIMITED)
    val outcomes = told.receiveAsFlow()

    private val merged = mutableStateMapOf<String, String>()

    /** Who the person with this [id] became here, or still is. */
    fun now(id: String): String = generateSequence(id) { merged[it] }.last()

    fun ask(question: PersonQuestion) = change(question)

    fun dismiss() = change(null)

    private fun change(to: PersonQuestion?) {
        if (busy) return
        question = to
        failure = null
    }

    /** Makes a [change], which the open question was about, if any, and says [done] unless it changed nothing. */
    fun change(
        change: PersonChange,
        done: String,
    ) = change(done) { store.change(change) }

    /** The same with where a face is; [onDone] follows once it changed something. */
    fun change(
        change: FaceChange,
        done: String,
        onDone: () -> Unit = {},
    ) = change(done, onDone = onDone) { store.change(change) }

    /** Says that the [face] with an id, which is one of [faces] alone, does not show the [person] with an id. */
    fun reject(
        face: String,
        faces: Faces.Of,
        person: String,
        done: String,
    ) {
        if (busy) return
        denied += face to person
        change(done, onUndone = { denied -= face to person }) { store.change(PersonChange.Reject(person, faces)) }
    }

    private fun change(
        done: String,
        onDone: () -> Unit = {},
        onUndone: () -> Unit = {},
        make: suspend () -> Undo?,
    ) {
        if (busy) return
        dismiss()
        work.launch {
            val undo = make() ?: return@launch
            said += 1
            onDone()
            told.send(
                PeopleOutcome.Done(done, {
                    undo()
                    onUndone()
                }),
            )
        }
    }

    fun merge(
        kept: String,
        other: String,
        done: String,
    ) = request(done, merged = other to kept) { store.merge(kept, other) }

    fun keepApart(
        person: String,
        other: String,
        done: String,
    ) = request(done) { store.keepApart(person, other) }

    private fun request(
        done: String,
        merged: Pair<String, String>? = null,
        send: suspend () -> Undo,
    ) {
        if (busy) return
        busy = true
        failure = null
        work.launch {
            try {
                val undo = send()
                merged?.let { (from, into) ->
                    // Whoever this one once became, they are themselves again.
                    this@PeopleEdits.merged -= into
                    this@PeopleEdits.merged[from] = into
                }
                question = null
                said += 1
                told.send(PeopleOutcome.Done(done, undo, merged?.first))
            } catch (e: ApiException) {
                if (question == null) told.send(PeopleOutcome.Failed(e)) else failure = e
            }
            busy = false
        }
    }

    fun undo(done: PeopleOutcome.Done) {
        done.merged?.let { merged -= it }
        work.launch {
            done.undo()
            said += 1
        }
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

/**
 * Says that the photos with these [keys] do not show the person whose page has them, or asks who it is instead. With
 * the photos of a grid go the rest of their stacks, but one that is looked at [alone] is meant alone.
 */
internal suspend fun PeopleEdits.correct(
    photos: PhotoSource,
    action: Action,
    keys: LongArray,
    alone: Boolean,
    labels: Labels,
) {
    val id = photos.person ?: return
    val person =
        photos.library
            .person(id)
            .first()
            ?.person ?: return
    val faces =
        if (alone) {
            val shown = keys.flatMap { photos.library.faces(it).first() }.filter { it.person?.id == id }
            Faces.Of(LongArray(shown.size) { shown[it].face.key })
        } else {
            Faces.InPhotos(id, keys)
        }
    if (action == Action.SOMEBODY_ELSE) {
        ask(PersonQuestion.Instead(person, faces, keys.size))
    } else {
        change(PersonChange.Reject(id, faces), labels.count(R.plurals.person_photos_removed, keys.size))
    }
}

@Composable
internal fun rememberPeopleEdits(library: Library): PeopleEdits =
    retain(library) { PeopleEdits(LibraryPeople(library)) }

/** Why the server did not do something about people. */
internal fun ApiException.peopleText(resources: Resources): String =
    resources.getString(
        when {
            this is ApiException.Unreachable -> R.string.people_needs_server
            this is ApiException.Refused && code == "person_not_found" -> R.string.refused_person_gone
            else -> R.string.people_failed
        },
    )

/** Tells in [messages] what came of the [edits], and takes one back if the user wants that. */
@Composable
internal fun PeopleOutcomes(
    edits: PeopleEdits,
    messages: SnackbarHostState,
) {
    val resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(edits, messages, resources, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            // The next one takes the place of the one before: a user may answer many questions in a row.
            edits.outcomes.collectLatest {
                when (it) {
                    is PeopleOutcome.Failed -> {
                        messages.showSnackbar(it.failure.peopleText(resources))
                    }

                    is PeopleOutcome.Done -> {
                        val undo = resources.getString(R.string.undo)
                        val answer = messages.showSnackbar(it.text, undo, duration = SnackbarDuration.Long)
                        if (answer == SnackbarResult.ActionPerformed) edits.undo(it)
                    }
                }
            }
        }
    }
}
