package elea.android.ui.photos.edit

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import elea.core.ApiException
import kotlinx.coroutines.flow.collectLatest

/** Something that is asked without the user as soon as it is clear [about] what, and what came of it. */
@Stable
internal class Question<K : Any, A>(
    /** Fails with an [ApiException]. */
    private val ask: suspend (K) -> A,
    /** Hears that the server does not do what it was said to. */
    private val onGone: suspend () -> Unit,
) {
    private sealed interface State<out K, out A> {
        data object Open : State<Nothing, Nothing>

        data class Answered<K, A>(
            val about: K,
            val answer: A,
        ) : State<K, A>

        data class Failed(
            val problem: SubjectProblem,
        ) : State<Nothing, Nothing>
    }

    class Answer<A>(
        val value: A,
    )

    private var state: State<K, A> by mutableStateOf(State.Open)
    private var attempt by mutableIntStateOf(0)

    /** Why there is no answer; null also while there may be one yet. */
    val problem: SubjectProblem? get() = (state as? State.Failed)?.problem

    /** What it is [about] this; null without an answer. */
    fun answerAbout(about: K): Answer<A>? =
        (state as? State.Answered)?.takeIf { it.about == about }?.let { Answer(it.answer) }

    /** Asks [about] what there is, and nothing for null, until it is cancelled, which gives up what is asked. */
    suspend fun follow(about: () -> K?) =
        snapshotFlow { about() to attempt }.collectLatest { (about, _) ->
            if (about == null || answerAbout(about) != null) return@collectLatest
            state = State.Open
            try {
                state = State.Answered(about, ask(about))
            } catch (e: ApiException) {
                val problem = SubjectProblem.of(e)
                state = State.Failed(problem)
                if (problem == SubjectProblem.DISABLED || problem == SubjectProblem.NO_MODEL) onGone()
            }
        }

    /** Tries once more what failed. */
    fun retry() {
        if (problem != null) attempt += 1
    }
}
