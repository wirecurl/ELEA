package elea.android.ui.people

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedIconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.rememberLabels
import elea.store.Asset
import elea.store.GuessedFace
import elea.store.Library

/** A photo of a crowd has more faces than anybody wants to name; those nobody knows wait behind a button. */
private const val UNKNOWN_SHOWN = 3

/** The faces of a photo in the order a list has them. */
internal class SortedFaces(
    faces: List<PhotoFace>,
) {
    private val seen = faces.filter { it.seen.place != null }

    /** Those with a name, or perhaps one. */
    val known = seen.filter { it.name != null || it.guess != null }
    val unknown = seen - known.toSet()

    /** Whom an edit cut away. They are in the photo all the same; nobody can say any more who the others were. */
    val away = faces.filter { it.seen.place == null && it.name != null }
}

/** What the list of the people in a photo has done on the photo itself. */
internal class OnPhoto(
    /** Shows where the face with a key is. */
    val point: (Long) -> Unit,
    /** Has the user frame somebody to add or, with its key, a face anew; null while that cannot be done. */
    val frame: ((Long?) -> Unit)?,
)

/**
 * The people an [asset] shows, for opening, naming, correcting, and answering the guesses of the server among what it
 * [knows][known] of them. Nothing is shown or framed on the photo without [onPhoto].
 */
@Composable
internal fun PeopleInPhoto(
    asset: Asset,
    library: Library,
    known: List<GuessedFace>,
    edits: PeopleEdits,
    onPhoto: OnPhoto?,
) {
    val faces by remember(library, asset.key) { library.faces(asset.key) }.collectAsStateWithLifecycle(emptyList())
    var showsAll by rememberSaveable(asset.key) { mutableStateOf(false) }
    val sorted = SortedFaces(photoFaces(faces, known, edits.denied))
    val shown = if (showsAll) sorted.unknown else sorted.unknown.take(UNKNOWN_SHOWN)
    val rows = sorted.known + shown + sorted.away
    val frame = onPhoto?.frame
    if (rows.isEmpty() && frame == null) return
    Column {
        Text(
            stringResource(R.string.people),
            Modifier.padding(bottom = 4.dp).semantics { heading() },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelMedium,
        )
        rows.forEach { key(it.seen.id) { FaceRow(it, asset.isShared, edits, onPhoto) } }
        val more = sorted.unknown.size - shown.size
        if (more > 0) {
            TextButton({ showsAll = true }) { Text(rememberLabels().count(R.plurals.faces_more, more)) }
        }
        if (frame != null) {
            TextButton({ frame(null) }, contentPadding = ButtonDefaults.TextButtonWithIconContentPadding) {
                EleaIcon(R.drawable.lucide_user_plus, null, Modifier.padding(end = 8.dp), 20.dp)
                Text(stringResource(R.string.face_add))
            }
        }
    }
}

@Composable
private fun FaceRow(
    face: PhotoFace,
    isShared: Boolean,
    edits: PeopleEdits,
    onPhoto: OnPhoto?,
) {
    val open = LocalOpenPerson.current
    val actions = rememberFaceActions(face, isShared, edits)
    val seen = face.seen
    val person = seen.person
    val guess = face.guess
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp),
        Arrangement.spacedBy(4.dp),
        Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .clip(MaterialTheme.shapes.medium)
                .then(
                    if (person != null) Modifier.clickable(role = Role.Button) { open(person.id) } else Modifier,
                ).semantics(mergeDescendants = true) {}
                .padding(vertical = 6.dp),
            Arrangement.spacedBy(16.dp),
            Alignment.CenterVertically,
        ) {
            FaceImage(seen.face, Modifier.size(48.dp))
            Column {
                Text(
                    when {
                        guess != null -> stringResource(R.string.people_is_this, guess.name)
                        person != null -> person.label()
                        else -> stringResource(R.string.face_unknown)
                    },
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodyLarge,
                )
                if (seen.place == null) {
                    Text(
                        stringResource(R.string.face_cut_away),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        }
        if (guess != null) {
            val border = ButtonDefaults.outlinedButtonBorder()
            OutlinedIconButton({ actions.assign(guess) }, border = border) {
                EleaIcon(R.drawable.lucide_check, stringResource(R.string.face_yes, guess.name))
            }
            OutlinedIconButton({ actions.reject(guess) }, border = border) {
                EleaIcon(R.drawable.lucide_x, stringResource(R.string.person_not_named, guess.name))
            }
        } else if (person?.name == null) {
            TextButton(actions::ask) { Text(stringResource(R.string.person_add_name)) }
        }
        Box {
            var menu by remember { mutableStateOf(false) }
            val name = person?.label() ?: guess?.name ?: stringResource(R.string.face_unknown)
            IconButton({ menu = true }) {
                EleaIcon(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.person_actions, name))
            }
            val inView = onPhoto?.takeIf { seen.place != null }
            FaceMenu(menu, actions, inView?.point, inView?.frame) { menu = false }
        }
    }
}
