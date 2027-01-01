package elea.android.ui.photos.edit

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.IconAction
import elea.android.ui.photos.Labels
import elea.android.ui.photos.WHOLE
import elea.android.ui.photos.decode
import elea.store.Asset
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** How many of the photos that were left out are named. */
private const val NAMED = 5

/** The photo of the selection by which the look is chosen. */
private class Example(
    val asset: Asset,
    val photo: Source.Ready,
)

/** Asks over everything else for the look the photos of a [run] get, and shows how far it is. Nothing while not asked. */
@Composable
internal fun LookPage(
    run: LookRun,
    library: Library,
    labels: Labels,
) {
    val question = run.question ?: return
    val title = labels.count(R.plurals.look_title, question.keys.size)
    BackHandler(onBack = run::close)
    Surface(
        Modifier.fillMaxSize().semantics { paneTitle = title },
        color = MaterialTheme.colorScheme.background,
    ) {
        val missed = run.missed
        if (missed != null && !run.isRunning) {
            MissedPhotos(run, missed, library, labels)
        } else {
            Choice(run, question, title, library, labels)
        }
    }
}

@Composable
private fun Choice(
    run: LookRun,
    question: LookQuestion,
    title: String,
    library: Library,
    labels: Labels,
) {
    val context = LocalContext.current.applicationContext
    var attempt by remember { mutableIntStateOf(0) }
    var isMissing by remember { mutableStateOf(false) }
    // Another one after a rotation would lose what was chosen.
    var found by retain(question) { mutableStateOf<Example?>(null) }
    LaunchedEffect(question, attempt) {
        if (found == null) {
            isMissing = false
            found = exampleOf(context, library, question.keys)
            isMissing = found == null
        }
    }
    val example = found ?: return Absent(isMissing, { attempt += 1 }, run::close, R.string.cancel)
    val state = rememberEditorState(example.asset, example.photo, library)
    val darkroom = rememberDarkroom(example.photo, state, library, example.asset.key)
    val looks = rememberLooks(example.photo, state, library, example.asset.key)
    val messages = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val resources = LocalResources.current
    val onTell = { text: Int ->
        messages.currentSnackbarData?.dismiss()
        scope.launch { messages.showSnackbar(resources.getString(text)) }
        Unit
    }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
        val (width, height) = maxWidth to maxHeight
        if (height < Tall || width > height * 1.2f) {
            Row {
                Stage(example, library, state, darkroom, labels, messages, Modifier.weight(1f).fillMaxHeight())
                Column(Modifier.width(SidePanel.coerceAtMost(width / 2)).fillMaxHeight()) {
                    Bar(title, run::close)
                    darkroom.lacking?.let { LackingNote(it) }
                    BoxWithConstraints(Modifier.weight(1f), Alignment.Center) {
                        if (run.isRunning) {
                            Progress(run, labels)
                        } else if (maxHeight < HighPanel) {
                            Column(Modifier.verticalScroll(rememberScrollState()).padding(vertical = 8.dp)) {
                                LookControls(state, looks, labels, null, onTell, LookSpace.BESIDE)
                                Notes(state, question, labels)
                            }
                        } else {
                            Column(Modifier.fillMaxSize().padding(vertical = 8.dp)) {
                                val room = Modifier.weight(1f)
                                LookControls(state, looks, labels, null, onTell, LookSpace.BESIDE_HIGH, room)
                                Notes(state, question, labels)
                            }
                        }
                    }
                    Apply(run, state, looks, labels)
                }
            }
        } else {
            Column {
                Bar(title, run::close)
                darkroom.lacking?.let { LackingNote(it) }
                Stage(example, library, state, darkroom, labels, messages, Modifier.weight(1f).fillMaxWidth())
                // As high as the controls it takes the place of, so that the photo stays put.
                var least by remember { mutableIntStateOf(0) }
                if (run.isRunning) {
                    val room = Modifier.heightIn(min = with(LocalDensity.current) { least.toDp() })
                    Box(room, Alignment.Center) { Progress(run, labels) }
                } else {
                    // Large text must leave some of the photo.
                    val most = Modifier.heightIn(max = height / 2).onSizeChanged { least = it.height }
                    Column(most.verticalScroll(rememberScrollState()).padding(vertical = 8.dp)) {
                        LookControls(state, looks, labels, null, onTell, LookSpace.BELOW)
                        Notes(state, question, labels)
                    }
                }
                Apply(run, state, looks, labels)
            }
        }
    }
}

/** The first photo, or while the server cannot be asked for that the first one the phone has, be it small. */
private suspend fun exampleOf(
    context: Context,
    library: Library,
    keys: List<Long>,
): Example? {
    val first = library.asset(keys.first()).first()
    val photo = first?.let { sourceOf(context, library, it) }
    if (photo is Source.Ready) return Example(first, photo)
    return keys.firstNotNullOfOrNull { key ->
        val image =
            listOf(Rendition.PREVIEW, Rendition.THUMBNAIL).firstNotNullOfOrNull { rendition ->
                library.unedited(key, rendition, fetch = false)?.let { decode(it, WHOLE) }
            }
        val asset = image?.let { library.asset(key).first() }
        asset?.let { Example(it, sourceOf(it, image)) }
    }
}

@Composable
private fun Stage(
    example: Example,
    library: Library,
    state: EditorState,
    darkroom: Darkroom,
    labels: Labels,
    messages: SnackbarHostState,
    modifier: Modifier,
) = Box(modifier) {
    val zoom = rememberSaveable(saver = StageZoom.Saver) { StageZoom() }
    FollowPhoto(example.asset, library, example.photo, state, zoom)
    val strength = strengthOf(state, labels).takeIf { state.colour.style?.isMixable == true }
    PhotoStage(state, darkroom, rememberGrain(state, darkroom, zoom), zoom, strength, Modifier.fillMaxSize())
    SnackbarHost(messages, Modifier.align(Alignment.BottomCenter))
}

@Composable
private fun Bar(
    title: String,
    onClose: () -> Unit,
) = Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
    IconAction(R.drawable.lucide_x, stringResource(R.string.cancel), onClick = onClose)
    Text(
        title,
        Modifier.weight(1f).padding(horizontal = 8.dp).semantics { heading() },
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.titleMedium,
    )
}

@Composable
private fun ColumnScope.Apply(
    run: LookRun,
    state: EditorState,
    looks: Looks,
    labels: Labels,
) {
    val pattern = state.colour.pattern
    Button(
        { pattern?.let(run::start) },
        Modifier.align(Alignment.CenterHorizontally).padding(16.dp, 4.dp, 16.dp, 12.dp),
        enabled = pattern != null && looks.awaited == null && !run.isRunning,
    ) { Text(labels.count(R.plurals.look_apply, run.count)) }
}

/** What happens to the photos that are not seen. */
@Composable
private fun Notes(
    state: EditorState,
    question: LookQuestion,
    labels: Labels,
) = Column(Modifier.padding(horizontal = 24.dp, vertical = 4.dp)) {
    listOfNotNull(
        question.videos.takeIf { it > 0 }?.let { labels.count(R.plurals.look_leaves_videos, it) },
        question.later.takeIf { it > 0 }?.let { labels.count(R.plurals.look_leaves_later, it) },
    ).forEach { Note(it) }
    // It keeps its room, or the photo would move with the first look.
    val isFitted = state.colour.style?.isExact == false
    Note(stringResource(R.string.look_each), if (isFitted) Modifier else Modifier.alpha(0f).clearAndSetSemantics {})
}

@Composable
private fun Note(
    text: String,
    modifier: Modifier = Modifier,
) = Text(
    text,
    modifier,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    style = MaterialTheme.typography.bodySmall,
)

@Composable
private fun Progress(
    run: LookRun,
    labels: Labels,
) = Column(
    Modifier.fillMaxWidth().padding(24.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterHorizontally,
) {
    LinearProgressIndicator({ run.done / run.count.coerceAtLeast(1).toFloat() }, Modifier.fillMaxWidth())
    Text(
        stringResource(R.string.look_progress, labels.number(run.done), labels.number(run.count)),
        style = MaterialTheme.typography.bodyMedium,
    )
}

/** Names the photos the look was not laid on, and why. */
@Composable
private fun MissedPhotos(
    run: LookRun,
    missed: Missed,
    library: Library,
    labels: Labels,
) = Box(Modifier.fillMaxSize().safeDrawingPadding(), Alignment.Center) {
    val names by produceState(emptyList(), missed) {
        value =
            missed.keys.take(NAMED).mapNotNull {
                library
                    .asset(it)
                    .first()
                    ?.file
                    ?.name
            }
    }
    val (title, why) =
        when (missed.problem) {
            Unfit.OFFLINE -> R.plurals.look_not_fitted_title to R.plurals.look_offline_text
            Unfit.NOT_READY -> R.plurals.look_not_ready_title to R.plurals.look_not_ready_text
            Unfit.FAILED -> R.plurals.look_not_fitted_title to R.plurals.look_failed_text
        }
    val count = missed.keys.size
    Column(Modifier.widthIn(max = 480.dp).padding(24.dp), Arrangement.spacedBy(12.dp)) {
        Column(
            Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
            Arrangement.spacedBy(12.dp),
        ) {
            Text(
                labels.count(title, count),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleLarge,
            )
            val rest = stringResource(R.string.look_rest_done).takeIf { run.hasSaved }
            Text(listOfNotNull(labels.count(why, count), rest).joinToString(" "))
            Column {
                val more = (count - names.size).takeIf { names.isNotEmpty() && it > 0 }
                (names + listOfNotNull(more?.let { labels.count(R.plurals.look_more_missed, it) })).forEach {
                    Text(
                        it,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        }
        Row(Modifier.align(Alignment.End), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            TextButton(run::close) { Text(stringResource(R.string.viewer_close)) }
            Button(run::retry) { Text(stringResource(R.string.try_again)) }
        }
    }
}
