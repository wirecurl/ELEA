package elea.android.ui.people

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.PhotosPage
import elea.android.ui.photos.Statement
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.rememberPhotos
import elea.android.ui.photos.rememberPhotosState
import elea.store.Library
import elea.store.PersonSummary
import elea.store.Subject
import elea.store.TimelineView
import kotlinx.coroutines.flow.map

/** What the store says of a person, which may be that there is none. */
private class Looked(
    val found: PersonSummary?,
)

/** The photos and videos that show the person with this [first] id, or who that became when two were made one here. */
@Composable
internal fun PersonPage(
    library: Library,
    first: String,
    onBack: () -> Unit,
) {
    val edits = rememberPeopleEdits(library)
    val id = edits.now(first)
    val looked by key(id) { remember(library) { library.person(id).map(::Looked) }.collectAsState(null) }
    // One who is becoming somebody else stays until it is known who.
    var last by remember { mutableStateOf<PersonSummary?>(null) }
    looked?.found?.let { last = it }
    val summary = looked?.let { look -> look.found ?: last.takeIf { edits.busy } } ?: last.takeIf { looked == null }
    val status by library.status.collectAsStateWithLifecycle()
    val shared by library.hasSharedLibrary.collectAsStateWithLifecycle(false)

    val photos = rememberPhotos(library, TimelineView.LIBRARY, subject = Subject(people = listOf(id)))
    val state = key(id) { rememberPhotosState() }
    val gone: (@Composable (PaddingValues) -> Unit)? =
        when {
            looked == null || (summary != null && photos.timeline?.size != 0) -> {
                null
            }

            summary == null -> {
                { covered ->
                    Statement(
                        R.drawable.lucide_user_x,
                        R.string.person_gone_title,
                        R.string.person_gone_text,
                        state.empty,
                        covered,
                    )
                }
            }

            else -> {
                { covered ->
                    Statement(
                        R.drawable.lucide_images,
                        R.string.person_empty_title,
                        R.string.person_empty_text,
                        state.empty,
                        covered,
                    )
                }
            }
        }
    PhotosPage(
        photos,
        summary?.person?.label() ?: stringResource(R.string.people),
        state,
        onBack,
        actions = {
            if (summary != null) {
                var asks by remember { mutableStateOf(false) }
                Box {
                    IconButton({ asks = true }) {
                        val label = stringResource(R.string.person_actions, summary.person.label())
                        EleaIcon(R.drawable.lucide_ellipsis_vertical, label)
                    }
                    PersonMenu(asks, summary, edits, online = status.problem == null, onDismiss = { asks = false })
                }
            }
        },
        header = { if (summary != null) PersonHeader(summary, edits, shared) },
        instead = gone,
        edits = edits,
    )
}

/** Who the person is, below the name; [saysLibrary] when that could be another one. */
@Composable
private fun PersonHeader(
    summary: PersonSummary,
    edits: PeopleEdits,
    saysLibrary: Boolean,
) {
    val person = summary.person
    val labels = rememberLabels()
    Row(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
            .padding(start = 20.dp, end = 20.dp, bottom = 16.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        FaceImage(summary.face, Modifier.size(72.dp))
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            val library = if (person.isShared) R.string.library_shared else R.string.library_personal
            Text(
                listOfNotNull(
                    summary.count(labels),
                    if (saysLibrary) stringResource(library) else null,
                    if (person.isHidden) stringResource(R.string.people_hidden) else null,
                ).joinToString(" · "),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
            if (person.name == null) {
                FilledTonalButton({ edits.ask(PersonQuestion.Name(person, summary.face)) }) {
                    EleaIcon(R.drawable.lucide_pencil, null, Modifier.padding(end = 8.dp), size = 18.dp)
                    Text(stringResource(R.string.person_add_name))
                }
            }
        }
    }
}
