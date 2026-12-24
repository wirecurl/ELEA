package elea.android.ui.places

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import elea.android.R
import elea.android.ui.photos.CoverImage
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Labels
import elea.android.ui.photos.wantCovers
import elea.store.PlaceSummary
import kotlinx.coroutines.launch

private val PinSize = 56.dp

/** The places on OpenStreetMap; places whose markers would overlap share one, which goes closer until they part. */
@Composable
internal fun PlacesMap(
    state: MapState,
    tiles: Tiles,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    onOpen: (PlaceSummary) -> Unit,
    modifier: Modifier = Modifier,
    notice: @Composable () -> Unit = {},
) {
    val scope = rememberCoroutineScope()
    val inView by remember(state) { derivedStateOf { state.clusters.filter { state.shows(it) } } }
    val pixels = with(LocalDensity.current) { PinSize.roundToPx() }
    LaunchedEffect(covers, inView, pixels) { covers.wantCovers(inView.map { it.lead.cover }, pixels) }

    MapSurface(state, tiles, stringResource(R.string.places_map_label), modifier, notice = notice) {
        inView.forEach { cluster ->
            key(cluster.key) {
                Pin(
                    cluster,
                    covers,
                    labels,
                    Modifier.offset {
                        val corner = Offset(PinSize.toPx(), PinSize.toPx()) / 2f
                        (state.frame.place(state.view, cluster.point) - corner).round()
                    },
                ) { scope.launch { if (!state.part(cluster)) onOpen(cluster.lead) } }
            }
        }
    }
}

/** Whether the marker of [cluster] is on the screen, at least with an edge. */
private fun MapState.shows(cluster: Cluster): Boolean {
    val reach = PinSize.value * frame.density
    val at = frame.place(view, cluster.point)
    return at.x > -reach && at.y > -reach && at.x < frame.width + reach && at.y < frame.height + reach
}

@Composable
private fun Pin(
    cluster: Cluster,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    modifier: Modifier,
    onClick: () -> Unit,
) {
    val count = labels.number(cluster.count)
    val label =
        labels.names(cluster.places.map { labels.city(it.place) }) + " · " +
            labels.count(R.plurals.timeline_count, cluster.count)
    Box(
        modifier.size(PinSize).clearAndSetSemantics {
            contentDescription = label
            role = Role.Button
            onClick {
                onClick()
                true
            }
        },
    ) {
        Surface(
            onClick,
            Modifier.fillMaxSize(),
            shape = RoundedCornerShape(14.dp),
            color = MaterialTheme.colorScheme.surfaceContainer,
            shadowElevation = 4.dp,
        ) {
            CoverImage(cluster.lead.cover, covers, Modifier.fillMaxSize().padding(2.dp).clip(RoundedCornerShape(12.dp)))
        }
        Text(
            count,
            Modifier
                .align(Alignment.TopEnd)
                .offset(8.dp, (-8).dp)
                .background(MaterialTheme.colorScheme.primary, CircleShape)
                .padding(horizontal = 7.dp, vertical = 2.dp),
            color = MaterialTheme.colorScheme.onPrimary,
            maxLines = 1,
            style = MaterialTheme.typography.labelMedium,
        )
    }
}
