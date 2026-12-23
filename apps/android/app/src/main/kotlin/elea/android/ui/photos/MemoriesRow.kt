package elea.android.ui.photos

import android.graphics.Bitmap
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.theme.Motion
import elea.store.Cover
import elea.store.Memory
import elea.store.Scope
import java.time.LocalDate

/** What is remembered on a [day] of the libraries in [scope], the latest year first. */
internal class Memories(
    val day: LocalDate,
    val scope: Scope,
    val all: List<Memory>,
)

private val CardSize = DpSize(208.dp, 128.dp)

/** Between the photos of a card. */
private val Gap = 2.dp

/** The [memories] as a row of cards, which takes no room while there are none; null until they are known. */
@Composable
internal fun MemoriesRow(
    memories: Memories?,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    onOpen: (Memories, Memory) -> Unit,
) {
    // The first ones are there at once, with the photos; only what changes later moves.
    if (memories == null) return
    val some = memories.takeIf { it.all.isNotEmpty() }
    // Keeps its cards while it leaves.
    var last by remember { mutableStateOf(some) }
    if (some != null) last = some
    AnimatedVisibility(
        visible = some != null,
        enter = expandVertically(Motion.control()) + fadeIn(Motion.control()),
        exit = shrinkVertically(Motion.control()) + fadeOut(Motion.control()),
    ) {
        last?.let { shown -> Cards(shown, covers, labels) { onOpen(shown, it) } }
    }
}

@Composable
private fun Cards(
    memories: Memories,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    onOpen: (Memory) -> Unit,
) {
    val state = rememberLazyListState()
    DisposableEffect(memories) {
        // Or a card that comes before the first one would lie out of sight.
        if (state.firstVisibleItemIndex == 0 && state.firstVisibleItemScrollOffset == 0) state.requestScrollToItem(0)
        onDispose {}
    }
    val pixels = with(LocalDensity.current) { CardSize.width.roundToPx() * 2 / 3 }
    LaunchedEffect(memories, covers, state, pixels) {
        val byYear = memories.all.associateBy { it.year }
        snapshotFlow { state.layoutInfo.visibleItemsInfo.mapNotNull { byYear[it.key] } }
            .collect { inView -> covers.wantCovers(inView.flatMap { it.cover }, pixels) }
    }
    val direction = LocalLayoutDirection.current
    val window = WindowInsets.safeDrawing.asPaddingValues()
    LazyRow(
        Modifier.fillMaxWidth(),
        state,
        PaddingValues(
            start = window.calculateStartPadding(direction) + 20.dp,
            end = window.calculateEndPadding(direction) + 20.dp,
            top = 8.dp,
            bottom = 12.dp,
        ),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(memories.all, key = { it.year }) { memory ->
            MemoryCard(memory, labels.yearsAgo(memories.day.year - memory.year), covers, labels) { onOpen(memory) }
        }
    }
}

@Composable
private fun MemoryCard(
    memory: Memory,
    ago: String,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    onClick: () -> Unit,
) {
    val days = labels.days(memory.firstDay, memory.lastDay)
    val count = labels.count(R.plurals.timeline_count, memory.count)
    val label = stringResource(R.string.memory_card, ago, days, count)
    Card(
        onClick,
        Modifier.size(CardSize).semantics { contentDescription = label },
        shape = RoundedCornerShape(16.dp),
    ) {
        Box(Modifier.fillMaxSize().clearAndSetSemantics {}) {
            Covers(memory.cover, covers)
            Column(
                Modifier
                    .align(Alignment.BottomStart)
                    .fillMaxWidth()
                    .background(Brush.verticalGradient(listOf(Color.Transparent, Scrim)))
                    .padding(start = 12.dp, top = 32.dp, end = 12.dp, bottom = 8.dp),
            ) {
                Text(
                    ago,
                    color = OnScrim,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    days,
                    color = OnScrim,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** The first cover large, the others beside it. */
@Composable
private fun Covers(
    covers: List<Cover>,
    images: ImageLoader<Bitmap>,
) = Row(Modifier.fillMaxSize(), Arrangement.spacedBy(Gap)) {
    covers.firstOrNull()?.let { CoverImage(it, images, Modifier.weight(2f).fillMaxHeight()) }
    if (covers.size > 1) {
        Column(Modifier.weight(1f), Arrangement.spacedBy(Gap)) {
            covers.drop(1).forEach { CoverImage(it, images, Modifier.weight(1f).fillMaxWidth()) }
        }
    }
}
