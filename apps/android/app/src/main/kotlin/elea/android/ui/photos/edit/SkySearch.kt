package elea.android.ui.photos.edit

import androidx.compose.runtime.Stable
import elea.core.Mask
import elea.core.Subject
import elea.core.SubjectKind
import elea.core.fullForSubject
import elea.core.subjectOf
import elea.engine.Start
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

/** What is known of a part of a photo that is to be improved. */
internal sealed interface Sought {
    /** It takes long and nobody wanted it yet. */
    data object Unasked : Sought

    data object Searching : Sought

    /** The photo has no clear one. */
    data object None : Sought

    /** The masks of the photo are of as many others as they can be. */
    data object Full : Sought

    data class Failed(
        val problem: SubjectProblem,
    ) : Sought

    data class Found(
        val subject: Subject,
        /** How strong each improvement of it begins. */
        val starts: List<Start>,
    ) : Sought
}

/** Finds out without being asked where the sky of a photo is and what suits it. */
@Stable
internal class SkySearch(
    private val finder: PhotoFinder,
    /** Those of the photo, which may tell where its sky is. */
    private val masks: () -> List<Mask>,
    /** Whether the server finds skies. */
    private val isOn: () -> Boolean,
    /** What suits the sky that is there; null when next to nothing of it is. */
    read: suspend (Subject) -> List<Start>?,
    onGone: suspend () -> Unit,
) {
    private val search = Question<Unit, String?>({ finder.find(SubjectKind.SKY) }, onGone)
    private val reading = Question(read, onGone)

    private val isFull get() = masks().fullForSubject(SubjectKind.SKY) != null

    private val sky: Subject?
        get() =
            masks().subjectOf(SubjectKind.SKY)
                ?: finder.knownOf(SubjectKind.SKY)
                ?: search.answerAbout(Unit)?.value?.let { Subject(it, SubjectKind.SKY) }

    /** Null where there is nothing to say of it. */
    val sought: Sought?
        get() {
            val sky = sky
            return when {
                isFull -> Sought.Full
                sky != null -> reading.answerAbout(sky).soughtOr(sky, reading.problem)
                !isOn() -> null
                search.answerAbout(Unit) != null -> Sought.None
                else -> search.problem?.let(Sought::Failed) ?: Sought.Searching
            }
        }

    /** Looks for it until it is cancelled. */
    suspend fun follow(): Unit =
        coroutineScope {
            launch { finder.learnFrom(SubjectKind.SKY, masks) }
            launch { search.follow { Unit.takeIf { sky == null && !isFull && isOn() } } }
            launch { reading.follow { sky.takeUnless { isFull } } }
        }

    /** Tries once more what failed. */
    fun retry() {
        search.retry()
        reading.retry()
    }
}

/** What is known where the [subject] is, once this tells what suits it. */
internal fun Question.Answer<List<Start>?>?.soughtOr(
    subject: Subject,
    problem: SubjectProblem?,
): Sought =
    when {
        this != null -> value?.let { Sought.Found(subject, it) } ?: Sought.None
        problem != null -> Sought.Failed(problem)
        else -> Sought.Searching
    }
