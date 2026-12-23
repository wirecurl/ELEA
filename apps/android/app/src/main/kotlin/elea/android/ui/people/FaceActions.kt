package elea.android.ui.people

import android.content.res.Resources
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.HorizontalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.store.FaceChange
import elea.store.Faces
import elea.store.Guess
import elea.store.GuessedFace
import elea.store.Person
import elea.store.PersonChange
import elea.store.SeenFace

/** A [seen] face, who it may be, unless that is known or was denied, and whether a user drew the frame around it. */
internal class PhotoFace(
    val seen: SeenFace,
    val guess: Guess?,
    val isDrawn: Boolean,
) {
    val name: String? get() = seen.person?.name
}

/** The [faces] of a photo with what only the server knows of them, less what the user [denied]. */
internal fun photoFaces(
    faces: List<SeenFace>,
    known: List<GuessedFace>,
    denied: Set<Pair<String, String>>,
): List<PhotoFace> {
    val byId = known.associateBy { it.id }
    return faces.map { seen ->
        val guess = byId[seen.id]?.suggestion.takeIf { seen.person?.name == null }
        PhotoFace(
            seen,
            guess?.takeIf { (seen.id to it.id) !in denied },
            isDrawn = seen.isDrawnHere || byId[seen.id]?.drawn == true,
        )
    }
}

/** What can be said about the [face] of a photo, the same on the photo and in its information. */
internal class FaceActions(
    val face: PhotoFace,
    private val isShared: Boolean,
    private val edits: PeopleEdits,
    private val resources: Resources,
) {
    private val key = face.seen.face.key
    private val faces = Faces.Of(longArrayOf(key))

    /** Asks who it is. A group nobody named yet is named as a whole, a face in none or in the wrong one on its own. */
    fun ask() {
        val person = face.seen.person
        edits.ask(
            if (person != null && person.name == null) {
                PersonQuestion.Name(person, face.seen.face)
            } else {
                PersonQuestion.Whose(face.seen.face, person, isShared)
            },
        )
    }

    fun assign(guess: Guess) =
        edits.change(PersonChange.Assign(guess.id, faces), resources.getString(R.string.face_assigned, guess.name))

    fun reject(guess: Guess) = reject(guess.id, guess.name)

    fun reject(person: Person) = reject(person.id, person.name)

    private fun reject(
        id: String,
        name: String?,
    ) {
        val done =
            if (name == null) {
                resources.getString(R.string.face_removed)
            } else {
                resources.getString(R.string.face_not_named, name)
            }
        edits.reject(face.seen.id, faces, id, done)
    }

    fun setCover(person: Person) =
        edits.change(PersonChange.Cover(person.id, key), resources.getString(R.string.person_cover_set))

    fun dismiss() {
        val done = if (face.isDrawn) R.string.face_frame_removed else R.string.face_dismissed
        edits.change(FaceChange.Dismiss(key), resources.getString(done))
    }
}

@Composable
internal fun rememberFaceActions(
    face: PhotoFace,
    isShared: Boolean,
    edits: PeopleEdits,
): FaceActions {
    val resources = LocalResources.current
    return remember(face, isShared, edits, resources) { FaceActions(face, isShared, edits, resources) }
}

/**
 * What can be done about a face. [onPoint] shows where it is and [onMove] lets the user move a frame somebody drew, each
 * null where that cannot be done.
 */
@Composable
internal fun FaceMenu(
    open: Boolean,
    actions: FaceActions,
    onPoint: ((Long) -> Unit)?,
    onMove: ((Long) -> Unit)?,
    onDismiss: () -> Unit,
) {
    val openPerson = LocalOpenPerson.current
    val face = actions.face
    val key = face.seen.face.key
    val person = face.seen.person
    val guess = face.guess
    val choose = { action: () -> Unit ->
        onDismiss()
        action()
    }
    DropdownMenu(open, onDismiss) {
        if (guess != null) {
            PersonMenuItem(R.drawable.lucide_check, stringResource(R.string.face_yes, guess.name)) {
                choose { actions.assign(guess) }
            }
            PersonMenuItem(R.drawable.lucide_x, stringResource(R.string.person_not_named, guess.name)) {
                choose { actions.reject(guess) }
            }
        }
        if (person != null) {
            val label =
                person.name?.let { stringResource(R.string.face_show_person, it) }
                    ?: stringResource(R.string.face_show_group)
            PersonMenuItem(R.drawable.lucide_images, label) { choose { openPerson(person.id) } }
        }
        if (onPoint != null) {
            PersonMenuItem(R.drawable.lucide_scan_face, stringResource(R.string.face_point)) { choose { onPoint(key) } }
        }
        if (person?.name == null && guess == null) {
            PersonMenuItem(R.drawable.lucide_pencil, stringResource(R.string.person_add_name)) { choose(actions::ask) }
        } else {
            PersonMenuItem(R.drawable.lucide_user_pen, stringResource(R.string.person_somebody_else)) {
                choose(actions::ask)
            }
        }
        if (person != null) {
            val label =
                person.name?.let { stringResource(R.string.person_not_named, it) }
                    ?: stringResource(R.string.person_not_them)
            PersonMenuItem(R.drawable.lucide_user_x, label) { choose { actions.reject(person) } }
            PersonMenuItem(R.drawable.lucide_image, stringResource(R.string.person_use_as_cover)) {
                choose { actions.setCover(person) }
            }
        }
        HorizontalDivider()
        if (face.isDrawn && onMove != null) {
            PersonMenuItem(R.drawable.lucide_square_dashed, stringResource(R.string.face_frame_move)) {
                choose { onMove(key) }
            }
        }
        if (face.isDrawn) {
            PersonMenuItem(R.drawable.lucide_trash, stringResource(R.string.face_frame_remove)) {
                choose(actions::dismiss)
            }
        } else {
            PersonMenuItem(R.drawable.lucide_ban, stringResource(R.string.face_not_a_face)) { choose(actions::dismiss) }
        }
    }
}
