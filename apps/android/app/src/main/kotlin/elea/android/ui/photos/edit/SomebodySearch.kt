package elea.android.ui.photos.edit

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import elea.core.MOST_SUBJECTS
import elea.core.Mask
import elea.core.PhotoPerson
import elea.core.PhotoPersons
import elea.core.Subject
import elea.core.SubjectKind
import elea.core.subjectOf
import elea.core.subjects
import elea.engine.LaidImprovement
import elea.engine.Start
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

/** Who can be improved: all persons of a photo, or one of them. */
@Immutable
internal data class Somebody(
    val subject: Subject,
    /** Null for all of them. */
    val person: PhotoPerson?,
    /** Whether the masks of the photo can be of them, too. */
    val isFree: Boolean,
)

/** What a server does about persons. */
@Immutable
internal data class PersonLevel(
    val isFound: Boolean,
    /** Whether it draws masks of all of them together. */
    val hasEveryone: Boolean,
)

/**
 * Finds out without being asked who is in a photo and what suits them. In one without anybody it is the subject that can
 * be improved, which takes the server long and is looked for only once the user [asks][ask].
 */
@Stable
internal class SomebodySearch(
    private val finder: PhotoFinder,
    private val masks: () -> List<Mask>,
    /** The improvement of somebody that those have; null without one. */
    private val laid: () -> LaidImprovement?,
    private val level: () -> PersonLevel,
    /** Whether another search comes first. */
    private val isHeld: () -> Boolean,
    asked: MutableState<Boolean>,
    held: MutableState<Subject?>,
    /** What suits somebody; null when next to nothing of them is there. */
    read: suspend (Subject) -> List<Start>?,
    onGone: suspend () -> Unit,
) {
    private var isAsked by asked

    /** Whom the user chose last or an improvement was of: when that goes, the next one is for the same. */
    private var held by held

    private val search = Question<Unit, PhotoPersons>({ finder.findPersons() }, onGone)
    private val subjectSearch = Question<Unit, String?>({ finder.find(SubjectKind.SUBJECT) }, onGone)
    private val reading = Question(read, onGone)

    private val found: PhotoPersons? get() = search.answerAbout(Unit)?.value
    private val isNobody get() = found?.persons?.isEmpty() == true

    /** What the masks are of without the improvement, whose place another one takes. */
    private val taken: List<Subject>
        get() {
            val own = laid()?.masks.orEmpty()
            return masks().filterIndexed { index, _ -> index !in own }.subjects
        }

    /** Those to choose from, all of them together first. */
    val choices: List<Somebody> by derivedStateOf {
        val taken = taken
        val found = found ?: return@derivedStateOf emptyList()
        val everyone = found.everyone?.takeIf { level().hasEveryone }
        val subjects =
            listOfNotNull(everyone?.let { Subject(it, SubjectKind.EVERYONE) to null }) +
                found.persons.map { Subject(it.map, SubjectKind.PERSON) to it }
        subjects.map { (subject, person) -> Somebody(subject, person, subject.isFreeBeside(taken)) }
    }

    /** Who or what an improvement is for; null while that is not known. */
    val subject: Subject? by derivedStateOf {
        val taken = taken
        laid()?.subject
            ?: this.held?.takeIf { it.isFreeBeside(taken) }
            ?: choices.find { it.isFree }?.subject
            // Masks that were made by hand tell where somebody is as well.
            ?: taken.find { it.isAnybody && taken.size >= MOST_SUBJECTS }
            ?: knownSubject.takeIf { isNobody && it?.isFreeBeside(taken) == true }
    }

    private val knownSubject get() = masks().subjectOf(SubjectKind.SUBJECT) ?: finder.knownOf(SubjectKind.SUBJECT)

    /** What it is about: what else the photo shows when nobody is in it. */
    val kind: SubjectKind
        get() {
            val isOfSubject = subject?.let { !it.isAnybody } ?: isNobody
            return if (isOfSubject) SubjectKind.SUBJECT else SubjectKind.PERSON
        }

    /** Null where there is nothing to say of them. */
    val sought: Sought?
        get() {
            val subject = subject
            return when {
                subject != null -> reading.answerAbout(subject).soughtOr(subject, reading.problem)
                !level().isFound -> null
                found == null -> search.problem?.let(Sought::Failed) ?: Sought.Searching
                taken.size >= MOST_SUBJECTS -> Sought.Full
                !isAsked -> Sought.Unasked
                subjectSearch.answerAbout(Unit) != null -> Sought.None
                else -> subjectSearch.problem?.let(Sought::Failed) ?: Sought.Searching
            }
        }

    /** Looks for them until it is cancelled. */
    suspend fun follow(): Unit =
        coroutineScope {
            launch { snapshotFlow { laid()?.subject }.collect { if (it != null) held = it } }
            launch { finder.learnFrom(SubjectKind.SUBJECT, masks) }
            launch { search.follow { Unit.takeIf { level().isFound && (isAsked || !isHeld()) } } }
            launch {
                subjectSearch.follow {
                    Unit.takeIf { isAsked && isNobody && sought !is Sought.Full && subject == null }
                }
            }
            launch { reading.follow { subject } }
        }

    /** The user wants to improve them: looks for what was not looked for yet, and once more for what failed. */
    fun ask() {
        isAsked = true
        listOf(search, subjectSearch, reading).forEach { it.retry() }
    }

    /** Has the next improvement be for this one. */
    fun choose(subject: Subject) {
        held = subject
    }
}

private val Subject.isAnybody get() = kind == SubjectKind.PERSON || kind == SubjectKind.EVERYONE

private fun Subject.isFreeBeside(taken: List<Subject>) = taken.size < MOST_SUBJECTS || this in taken
