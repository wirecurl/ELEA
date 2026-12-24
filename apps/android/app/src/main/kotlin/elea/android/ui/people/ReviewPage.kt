package elea.android.ui.people

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.Page
import elea.android.ui.components.PageScroll
import elea.android.ui.components.Readable
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.Labels
import elea.android.ui.photos.LeftOutFilter
import elea.android.ui.photos.Messages
import elea.android.ui.photos.Refreshing
import elea.android.ui.photos.ShownLibraries
import elea.android.ui.photos.Statement
import elea.android.ui.photos.rememberLabels
import elea.core.ApiException
import elea.store.Faces
import elea.store.Library
import elea.store.PersonChange
import elea.store.PersonSummary
import elea.store.SuggestedFaces
import elea.store.Suggestions
import kotlinx.coroutines.launch

/** Who may be whom in the [libraries], for the user to answer; only the server knows what it is not sure of. */
@Composable
internal fun ReviewPage(
    library: Library,
    libraries: ShownLibraries,
    nav: Nav,
) {
    val scope = libraries.scope
    val edits = rememberPeopleEdits(library)
    val review = retain(library, scope) { Review { library.suggestions(scope) } }
    val people by remember(library, scope) { library.people(scope) }.collectAsStateWithLifecycle(null)
    val status by library.status.collectAsStateWithLifecycle()
    val messages = remember { SnackbarHostState() }
    val list = rememberLazyListState()
    val empty = rememberScrollState()
    val labels = rememberLabels()
    val work = rememberCoroutineScope()
    // Every answer, here or elsewhere, may settle a question or raise another, once the server has it.
    LaunchedEffect(review, people, edits.said, status.problem, status.waiting == 0) { review.load() }

    val shown = review.suggestions
    val hasSome = shown != null && (shown.alike.isNotEmpty() || shown.faces.isNotEmpty())
    Page(
        stringResource(R.string.people_review_title),
        remember(hasSome) { if (hasSome) list.pageScroll() else PageScroll { empty.value } },
        onBack = nav::back,
        actions = { LeftOutFilter(libraries) },
    ) { covered ->
        Box(Modifier.fillMaxSize()) {
            Refreshing(
                {
                    library.refresh()
                    review.load()
                },
                covered,
            ) {
                val failure = review.failure
                when {
                    hasSome -> {
                        LazyColumn(
                            Modifier.fillMaxSize(),
                            list,
                            covered,
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            item {
                                Readable {
                                    Text(
                                        stringResource(R.string.people_review_text),
                                        Modifier.fillMaxWidth().padding(horizontal = 20.dp),
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        style = MaterialTheme.typography.bodyMedium,
                                    )
                                }
                            }
                            items(shown.alike, { (one, other) -> "${one.person.id} ${other.person.id}" }) {
                                Question(Modifier.animateItem()) { AlikeQuestion(it, edits, labels, nav::openPerson) }
                            }
                            items(shown.faces, { it.person.person.id }) {
                                Question(Modifier.animateItem()) {
                                    FacesQuestion(it, edits, labels, review::leaveOut, nav::openPerson)
                                }
                            }
                        }
                    }

                    failure != null -> {
                        val offline = failure is ApiException.Unreachable
                        Statement(
                            R.drawable.lucide_cloud_off,
                            if (offline) R.string.sync_offline else R.string.sync_server,
                            if (offline) R.string.people_offline_text else R.string.sync_server_text,
                            empty,
                            covered,
                        ) {
                            OutlinedButton({ work.launch { review.load() } }) {
                                Text(stringResource(R.string.try_again))
                            }
                        }
                    }

                    shown == null -> {
                        val (title, text) = R.string.people_review_loading_title to R.string.people_review_loading_text
                        Statement(null, title, text, empty, covered)
                    }

                    else -> {
                        val (title, text) = R.string.people_reviewed_title to R.string.people_reviewed_text
                        Statement(R.drawable.lucide_circle_check, title, text, empty, covered)
                    }
                }
            }
            Messages(library, messages, Modifier.align(Alignment.BottomCenter).padding(covered))
        }
    }
    PeopleOutcomes(edits, messages)
}

/** The questions there are; those that were there stay while they are asked for again. */
internal class Review(
    private val ask: suspend () -> Suggestions,
) {
    var suggestions by mutableStateOf<Suggestions?>(null)
        private set

    /** Why there are none, if they could not be asked for. */
    var failure by mutableStateOf<ApiException?>(null)
        private set

    suspend fun load() {
        try {
            suggestions = ask()
            failure = null
        } catch (e: ApiException) {
            failure = e
        }
    }

    /** Asks no more about the [faces], which the user just did; the server may not be there to say so. */
    fun leaveOut(faces: Set<Long>) {
        val now = suggestions ?: return
        val left =
            now.faces.mapNotNull { asked ->
                val open = asked.faces.filter { it.key !in faces }
                val count = asked.count - (asked.faces.size - open.size)
                if (open.isEmpty()) null else SuggestedFaces(asked.person, open, count)
            }
        suggestions = Suggestions(now.alike, left)
    }
}

@Composable
private fun Question(
    modifier: Modifier,
    content: @Composable () -> Unit,
) = Readable(modifier) {
    Card(
        Modifier.fillMaxWidth().padding(horizontal = 12.dp),
        shape = MaterialTheme.shapes.extraLarge,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
    ) {
        Column(Modifier.padding(16.dp), Arrangement.spacedBy(16.dp)) { content() }
    }
}

/** Two people who may be one. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AlikeQuestion(
    pair: Pair<PersonSummary, PersonSummary>,
    edits: PeopleEdits,
    labels: Labels,
    onOpen: (String) -> Unit,
) {
    val resources = LocalResources.current
    val (kept, other) = keptFirst(pair)
    Text(
        stringResource(R.string.people_alike_title),
        Modifier.semantics { heading() },
        style = MaterialTheme.typography.titleLarge,
    )
    FlowRow(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf(kept, other).forEach { AlikePerson(it, labels) { onOpen(it.person.id) } }
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(
            {
                val done = resources.getString(R.string.person_merged, kept.person.label(resources))
                edits.merge(kept.person.id, other.person.id, done)
            },
            enabled = !edits.busy,
        ) { Text(stringResource(R.string.people_alike_yes)) }
        OutlinedButton(
            {
                edits.keepApart(kept.person.id, other.person.id, resources.getString(R.string.people_kept_apart))
            },
            enabled = !edits.busy,
        ) { Text(stringResource(R.string.people_alike_no)) }
    }
}

@Composable
private fun AlikePerson(
    summary: PersonSummary,
    labels: Labels,
    onOpen: () -> Unit,
) = Column(
    Modifier
        .widthIn(max = 140.dp)
        .clip(MaterialTheme.shapes.large)
        .clickable(role = Role.Button, onClick = onOpen)
        .padding(8.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
) {
    FaceImage(summary.face, Modifier.size(96.dp))
    Text(
        summary.person.label(),
        Modifier.padding(top = 8.dp),
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
        textAlign = TextAlign.Center,
        style = MaterialTheme.typography.titleSmall,
    )
    Text(
        summary.count(labels),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
}

/**
 * Faces that may be a person's. The answer is for those picked, or for all shown while none is; the others wait for an
 * answer of their own.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FacesQuestion(
    suggested: SuggestedFaces,
    edits: PeopleEdits,
    labels: Labels,
    onAnswer: (Set<Long>) -> Unit,
    onOpen: (String) -> Unit,
) {
    val resources = LocalResources.current
    val person = suggested.person.person
    val name = person.label()
    var picked by remember { mutableStateOf(emptySet<Long>()) }
    // Faces answered elsewhere meanwhile are gone from the list, and from the answer.
    val chosen = suggested.faces.map { it.key }.filter { it in picked }
    val keys = chosen.ifEmpty { suggested.faces.map { it.key } }
    Row(
        Modifier.clip(MaterialTheme.shapes.large).clickable(role = Role.Button) { onOpen(person.id) },
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        FaceImage(suggested.person.face, Modifier.size(64.dp))
        Column {
            Text(
                stringResource(R.string.people_is_this, name),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleLarge,
            )
            Text(
                labels.count(R.plurals.people_suggested_count, suggested.count),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        suggested.faces.forEachIndexed { index, face ->
            val label = resources.getString(R.string.face_number, labels.number(index + 1))
            val isPicked = face.key in picked
            FaceImage(
                face,
                Modifier
                    .size(76.dp)
                    .clip(CircleShape)
                    .faceRing(isPicked)
                    .toggleable(isPicked, role = Role.Checkbox) {
                        picked = if (it) picked + face.key else picked - face.key
                    }.semantics { contentDescription = label },
            )
        }
    }
    val (yes, no) =
        if (chosen.isEmpty()) {
            R.plurals.people_yes_all to R.plurals.people_no_all
        } else {
            R.plurals.people_yes_some to R.plurals.people_no_some
        }
    val answer = { change: PersonChange, done: Int ->
        edits.change(change, labels.count(done, keys.size, name))
        onAnswer(keys.toSet())
    }
    val faces = Faces.Of(keys.toLongArray())
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(
            { answer(PersonChange.Assign(person.id, faces), R.plurals.people_faces_confirmed) },
            enabled = !edits.busy,
        ) { Text(labels.count(yes, keys.size)) }
        OutlinedButton(
            { answer(PersonChange.Reject(person.id, faces), R.plurals.people_faces_refused) },
            enabled = !edits.busy,
        ) { Text(labels.count(no, keys.size)) }
    }
}
