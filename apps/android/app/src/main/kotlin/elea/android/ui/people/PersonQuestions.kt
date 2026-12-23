package elea.android.ui.people

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.photos.rememberLabels
import elea.store.Face
import elea.store.FaceChange
import elea.store.Faces
import elea.store.Library
import elea.store.Person
import elea.store.PersonChange
import elea.store.PersonSummary
import elea.store.Scope
import elea.store.Whose

/**
 * Asks what [edits] has to ask; [onInstead] follows once photos are given to somebody else, [onFramed] once somebody was
 * added to a photo.
 */
@Composable
internal fun PersonQuestions(
    library: Library,
    edits: PeopleEdits,
    onInstead: () -> Unit = {},
    onFramed: () -> Unit = {},
) {
    val resources = LocalResources.current
    val labels = rememberLabels()
    val named = { change: PersonChange, name: String ->
        edits.change(change, resources.getString(R.string.person_named, name))
    }
    val merge = { person: Person, into: PersonSummary ->
        val done = resources.getString(R.string.person_merged, into.person.label(resources))
        edits.merge(into.person.id, person.id, done)
    }
    when (val question = edits.question) {
        is PersonQuestion.Name -> {
            val person = question.person
            WhoSheet(
                library,
                edits,
                stringResource(if (person.name == null) R.string.person_name_title else R.string.person_rename_title),
                person.isShared,
                except = person,
                face = question.face,
                initial = person.name.orEmpty(),
                merges = true,
                onPerson = { merge(person, it) },
                onName = { name ->
                    if (name == person.name) edits.dismiss() else named(PersonChange.Rename(person.id, name), name)
                },
            )
        }

        is PersonQuestion.Merge -> {
            WhoSheet(
                library,
                edits,
                stringResource(R.string.person_merge_title),
                question.person.isShared,
                except = question.person,
                text = stringResource(R.string.person_merge_text),
                face = question.face,
                merges = true,
                onPerson = { merge(question.person, it) },
            )
        }

        is PersonQuestion.Whose -> {
            val faces = Faces.Of(longArrayOf(question.face.key))
            WhoSheet(
                library,
                edits,
                stringResource(R.string.person_name_title),
                question.isShared,
                except = question.person,
                face = question.face,
                onPerson = { (person) ->
                    val done = resources.getString(R.string.face_assigned, person.label(resources))
                    edits.change(PersonChange.Assign(person.id, faces), done)
                },
                onName = { named(PersonChange.Create(faces, it), it) },
            )
        }

        is PersonQuestion.Framed -> {
            val add = { whose: Whose ->
                val change = FaceChange.Add(question.photo, question.place, question.rendering, whose)
                edits.change(change, resources.getString(R.string.face_added), onFramed)
            }
            WhoSheet(
                library,
                edits,
                stringResource(R.string.person_name_title),
                question.isShared,
                except = null,
                onPerson = { (person) -> add(Whose.Of(person.id)) },
                onName = { add(Whose.New(it)) },
            )
        }

        is PersonQuestion.Instead -> {
            val faces = question.faces
            val give = { change: PersonChange, name: String ->
                edits.change(change, labels.count(R.plurals.person_photos_moved, question.photos, name))
                onInstead()
            }
            WhoSheet(
                library,
                edits,
                stringResource(R.string.person_who_title),
                question.person.isShared,
                except = question.person,
                text = labels.count(R.plurals.person_who_text, question.photos),
                onPerson = { (person) -> give(PersonChange.Assign(person.id, faces), person.label(resources)) },
                onName = { give(PersonChange.Create(faces, it), it) },
            )
        }

        is PersonQuestion.Cover -> {
            CoverSheet(library, question.person, question.face, onDismiss = edits::dismiss) {
                val done = resources.getString(R.string.person_cover_set)
                edits.change(PersonChange.Cover(question.person.id, it.key), done)
            }
        }

        null -> {}
    }
}

/** Asks who somebody of the shared or the personal library is, whose people never mix. */
@Composable
private fun WhoSheet(
    library: Library,
    edits: PeopleEdits,
    title: String,
    isShared: Boolean,
    except: Person?,
    text: String? = null,
    face: Face? = null,
    initial: String = "",
    merges: Boolean = false,
    onPerson: (PersonSummary) -> Unit,
    onName: ((String) -> Unit)? = null,
) {
    val labels = rememberLabels()
    val scope = if (isShared) Scope.SHARED else Scope.PERSONAL
    val people by remember(library, scope) { library.people(scope) }.collectAsStateWithLifecycle(null)
    val read = people ?: return
    PersonSheet(
        title,
        remember(read, labels, except) { read.all.choices(labels.sorting(), except?.id) },
        text,
        face,
        initial,
        merges,
        edits.busy,
        edits.failure?.peopleText(LocalResources.current),
        onPerson,
        onName,
        // Asked anew, it no longer says what failed.
        onBack = { edits.question?.let(edits::ask) },
        onDismiss = edits::dismiss,
    )
}

/** Asks which of their faces, of which [current] is the one now, stands for the [person]. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CoverSheet(
    library: Library,
    person: Person,
    current: Face?,
    onDismiss: () -> Unit,
    onChoose: (Face) -> Unit,
) {
    val faces by produceState(emptyList<Face>(), library, person.id) { value = library.facesOf(person.id) }
    val labels = rememberLabels()
    ModalBottomSheet(
        onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = MaterialTheme.colorScheme.surfaceContainer,
    ) {
        LazyVerticalGrid(
            GridCells.Adaptive(80.dp),
            Modifier.selectableGroup(),
            contentPadding = PaddingValues(start = 24.dp, end = 24.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item(span = { GridItemSpan(maxLineSpan) }) {
                Column(Modifier.padding(bottom = 4.dp), Arrangement.spacedBy(4.dp)) {
                    Text(
                        stringResource(R.string.person_cover_title),
                        Modifier.semantics { heading() },
                        style = MaterialTheme.typography.titleLarge,
                    )
                    Text(
                        person.name?.let { stringResource(R.string.person_cover_text, it) }
                            ?: stringResource(R.string.person_cover_unnamed_text),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
            itemsIndexed(faces, { _, face -> face.key }) { index, face ->
                val label = stringResource(R.string.face_number, labels.number(index + 1))
                val chosen = face.key == current?.key
                FaceImage(
                    face,
                    Modifier
                        .fillMaxWidth()
                        .aspectRatio(1f)
                        .clip(CircleShape)
                        .faceRing(chosen)
                        .selectable(chosen, role = Role.RadioButton) { if (chosen) onDismiss() else onChoose(face) }
                        .semantics { contentDescription = label },
                )
            }
        }
    }
}

/** Marks a face that is [chosen] among others. */
@Composable
internal fun Modifier.faceRing(chosen: Boolean): Modifier =
    if (chosen) border(3.dp, MaterialTheme.colorScheme.primary, CircleShape).padding(6.dp) else this
