package elea.android.ui.people

import androidx.annotation.StringRes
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
import androidx.compose.material3.DropdownMenu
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
import androidx.compose.ui.platform.LocalResources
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
import elea.store.Faces
import elea.store.Guess
import elea.store.GuessedFace
import elea.store.Library
import elea.store.PersonChange
import elea.store.SeenFace

/** A photo of a crowd has more faces than anybody wants to name; those nobody knows wait behind a button. */
private const val UNKNOWN_SHOWN = 3

/** A [seen] face and who it may be, unless that is known or was denied. */
internal class PhotoFace(
    val seen: SeenFace,
    val guess: Guess?,
)

/** The faces of a photo to show first, which have a name or may have one, and the others. */
internal fun sorted(
    faces: List<SeenFace>,
    guesses: List<GuessedFace>,
    denied: Set<String>,
): Pair<List<PhotoFace>, List<PhotoFace>> {
    val byId = guesses.associate { it.id to it.suggestion }
    return faces
        .map { PhotoFace(it, byId[it.id].takeIf { _ -> it.person?.name == null && it.id !in denied }) }
        .partition { it.seen.person?.name != null || it.guess != null }
}

/** The people an [asset] shows, for opening, naming, correcting, and answering the [guesses] of the server. */
@Composable
internal fun PeopleInPhoto(
    asset: Asset,
    library: Library,
    guesses: List<GuessedFace>,
    edits: PeopleEdits,
) {
    val faces by remember(library, asset.key) { library.faces(asset.key) }.collectAsStateWithLifecycle(emptyList())
    var showsAll by rememberSaveable(asset.key) { mutableStateOf(false) }
    // The guesses are of the time the sheet was opened.
    var denied by remember(asset.key) { mutableStateOf(emptySet<String>()) }
    if (faces.isEmpty()) return
    val (known, unknown) = sorted(faces, guesses, denied)
    val shown = if (showsAll) unknown else unknown.take(UNKNOWN_SHOWN)
    Column {
        Text(
            stringResource(R.string.people),
            Modifier.padding(bottom = 4.dp).semantics { heading() },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelMedium,
        )
        (known + shown).forEach {
            val id = it.seen.id
            key(id) {
                FaceRow(it, asset.isShared, edits) { isDenied -> if (isDenied) denied += id else denied -= id }
            }
        }
        val more = unknown.size - shown.size
        if (more > 0) {
            TextButton({ showsAll = true }) { Text(rememberLabels().count(R.plurals.faces_more, more)) }
        }
    }
}

@Composable
private fun FaceRow(
    face: PhotoFace,
    isShared: Boolean,
    edits: PeopleEdits,
    onDeny: (Boolean) -> Unit,
) {
    val resources = LocalResources.current
    val open = LocalOpenPerson.current
    val seen = face.seen
    val person = seen.person
    val guess = face.guess
    val faces = Faces.Of(longArrayOf(seen.face.key))
    // A group nobody named yet is named as a whole; a face that is in none, or in the wrong one, on its own.
    val ask = {
        edits.ask(
            if (person != null && person.name == null) {
                PersonQuestion.Name(person, seen.face)
            } else {
                PersonQuestion.Whose(seen.face, person, isShared)
            },
        )
    }
    val reject = { id: String, name: String? ->
        val done =
            if (name == null) {
                resources.getString(R.string.face_removed)
            } else {
                resources.getString(R.string.face_not_named, name)
            }
        edits.change(PersonChange.Reject(id, faces), done, onUndone = { onDeny(false) })
        onDeny(true)
    }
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
        }
        if (guess != null) {
            val border = ButtonDefaults.outlinedButtonBorder()
            OutlinedIconButton({
                val done = resources.getString(R.string.face_assigned, guess.name)
                edits.change(PersonChange.Assign(guess.id, faces), done)
            }, border = border) { EleaIcon(R.drawable.lucide_check, stringResource(R.string.face_yes, guess.name)) }
            OutlinedIconButton({ reject(guess.id, guess.name) }, border = border) {
                EleaIcon(R.drawable.lucide_x, stringResource(R.string.person_not_named, guess.name))
            }
        } else if (person?.name == null) {
            TextButton(ask) { Text(stringResource(R.string.person_add_name)) }
        }
        if (person != null || guess != null) {
            FaceMenu(
                person?.label() ?: guess?.name.orEmpty(),
                nameLabel =
                    if (person?.name == null &&
                        guess == null
                    ) {
                        R.string.person_add_name
                    } else {
                        R.string.person_somebody_else
                    },
                onName = ask,
                onReject = person?.let { { reject(it.id, it.name) } },
                rejectLabel =
                    person?.name?.let { stringResource(R.string.person_not_named, it) }
                        ?: stringResource(R.string.person_not_them),
                onCover =
                    person?.let {
                        {
                            val done = resources.getString(R.string.person_cover_set)
                            edits.change(PersonChange.Cover(it.id, seen.face.key), done)
                        }
                    },
            )
        }
    }
}

/** What can be done with a face of the person [name], or of whom it may show. */
@Composable
private fun FaceMenu(
    name: String,
    @StringRes nameLabel: Int,
    onName: () -> Unit,
    onReject: (() -> Unit)?,
    rejectLabel: String,
    onCover: (() -> Unit)?,
) {
    var open by remember { mutableStateOf(false) }
    val choose = { action: () -> Unit ->
        open = false
        action()
    }
    Box {
        IconButton({ open = true }) {
            EleaIcon(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.person_actions, name))
        }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            PersonMenuItem(R.drawable.lucide_user_pen, stringResource(nameLabel)) { choose(onName) }
            if (onReject != null) PersonMenuItem(R.drawable.lucide_user_x, rejectLabel) { choose(onReject) }
            if (onCover != null) {
                PersonMenuItem(R.drawable.lucide_image, stringResource(R.string.person_use_as_cover)) {
                    choose(onCover)
                }
            }
        }
    }
}
