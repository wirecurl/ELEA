package elea.android.ui.photos.copies

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.photos.edit.unlessRefused
import elea.android.ui.photos.versions.ShownState
import elea.android.ui.photos.versions.StateTile
import elea.android.ui.photos.versions.isAlike
import elea.android.ui.photos.versions.key
import elea.android.ui.photos.versions.rememberTiles
import elea.android.ui.photos.versions.statesOf
import elea.store.Asset
import elea.store.COPY_VERSIONS_SINCE
import elea.store.Library
import elea.store.PhotoState
import kotlinx.coroutines.flow.flowOf

/** What a photo can be copied as, and what of it is [ticked]: before anybody did so, what it shows. */
internal class CopiedVersions(
    val states: List<ShownState>,
    val ticked: List<ShownState>,
) {
    /** The states to order; none for what the photo shows alone, which every server knows. */
    val toOrder: List<PhotoState>
        get() = if (ticked.all { it.isShown }) emptyList() else ticked.map { it.state }

    /** The keys of those that are ticked after [state] was tapped. */
    fun after(state: ShownState): List<String> = states.filter { (it in ticked) != (it == state) }.map { it.key }

    companion object {
        /** One this app does not know can only go along as what the photo shows, where everybody sees what it is. */
        fun canGo(state: ShownState) = state.isKnown || state.isShown

        fun of(
            states: List<ShownState>,
            keys: List<String>?,
        ) = CopiedVersions(states, states.filter { if (keys == null) it.isShown else it.key in keys })

        /** The keys of those among [states] that were ordered [before], to begin with them again. */
        fun keysOf(
            states: List<ShownState>,
            before: List<PhotoState>,
        ): List<String>? =
            before.takeIf { it.isNotEmpty() }?.let {
                states.filter { state -> it.any { isAlike(it.text, state.state.text) } }.map { it.key }
            }
    }
}

/** The one photo to copy with its versions; null when there is nothing to choose. */
@Composable
internal fun versionedPhoto(
    subject: CopySubject,
    library: Library,
): Asset? {
    val level by library.serverCopying.level.collectAsStateWithLifecycle()
    LaunchedEffect(library) { if (level < COPY_VERSIONS_SINCE) unlessRefused { library.serverCopying.refresh() } }
    val key = subject.keys.singleOrNull()?.takeIf { subject.videos == 0 && level >= COPY_VERSIONS_SINCE }
    val photo by remember(library, key) { key?.let(library::asset) ?: flowOf(null) }
        .collectAsStateWithLifecycle(null)
    return photo?.takeIf { it.versions.isNotEmpty() }
}

internal fun statesToCopy(photo: Asset): List<ShownState> = statesOf(photo.edit, photo.versions)

/** The states of the [photo] to tick. */
@Composable
internal fun VersionChoice(
    photo: Asset,
    versions: CopiedVersions,
    library: Library,
    onTick: (List<String>) -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
    Text(
        stringResource(R.string.versions),
        Modifier.semantics { heading() },
        style = MaterialTheme.typography.titleMedium,
    )
    val tiles = rememberTiles(library, photo)
    // Among many what goes along would be out of sight.
    val first = remember(photo.key) { versions.states.indexOfFirst { it in versions.ticked }.coerceAtLeast(0) }
    LazyRow(state = rememberLazyListState(first)) {
        items(versions.states, key = { it.key }) { state ->
            StateTile(
                state,
                isPicked = state in versions.ticked,
                tiles,
                onPick = { onTick(versions.after(state)) },
                ticks = true,
                enabled = CopiedVersions.canGo(state),
            )
        }
    }
}
