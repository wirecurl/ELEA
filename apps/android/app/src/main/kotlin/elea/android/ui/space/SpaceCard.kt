package elea.android.ui.space

import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.backup.AttentionCard
import elea.android.ui.backup.rememberOnResume
import elea.android.ui.components.GroupRow
import elea.android.ui.components.RowGroup
import elea.android.ui.photos.rememberLabels
import elea.media.MediaStoreIndex
import elea.store.Library
import elea.store.SpaceState
import elea.store.total
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/** The way to freeing up space, more than a row when much could go or when it is to be told what went. */
@Composable
internal fun SpaceCard(
    library: Library,
    onOpen: () -> Unit,
) {
    val title = stringResource(R.string.space_title)
    if (!canFreeSpace) {
        RowGroup { GroupRow(title, summary = stringResource(R.string.space_android_10)) }
        return
    }
    val context = LocalContext.current.applicationContext
    val labels = rememberLabels()
    val access = rememberOnResume { MediaStoreIndex(it).access() }
    val amounts =
        remember(library) {
            library.space
                .spares(MediaStoreIndex(context))
                .map { total(it.all) }
                .distinctUntilChanged()
        }
    val amount by amounts.collectAsStateWithLifecycle(null)
    val state by library.space.state.collectAsStateWithLifecycle()
    val done = state as? SpaceState.Done
    val spare = amount
    if (done != null) {
        AttentionCard(R.drawable.lucide_smartphone, stringResource(outcomeTitle(done)), outcome(done, labels)) {
            TextButton(library.space::dismiss) { Text(stringResource(R.string.space_close)) }
        }
    } else if (spare != null && spare.bytes >= MUCH) {
        AttentionCard(
            R.drawable.lucide_smartphone,
            title,
            stringResource(R.string.space_hint_text, described(spare, labels), labels.bytes(spare.bytes)),
        ) { FilledTonalButton(onOpen) { Text(stringResource(R.string.space_hint_open)) } }
    } else {
        val summary =
            when {
                !access.all || !access.locations -> stringResource(R.string.space_needs_access)
                spare == null -> null
                spare.files == 0 -> stringResource(R.string.space_available_none)
                else -> stringResource(R.string.space_available, labels.bytes(spare.bytes))
            }
        RowGroup { GroupRow(title, summary = summary, onClick = onOpen) }
    }
}

/** From how many bytes on it is worth more than a row. */
private const val MUCH = 1_000_000_000L
