package elea.android.ui.photos

import android.view.accessibility.AccessibilityManager
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.ScrollAxisRange
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.verticalScrollAxisRange
import androidx.compose.ui.unit.Constraints
import elea.android.R
import elea.store.Month
import elea.store.PlacedBy
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** Tells services such as TalkBack that the grid scrolls, and how far down it is. */
internal fun Modifier.gridSemantics(state: GridState): Modifier =
    semantics { verticalScrollAxisRange = ScrollAxisRange(value = { state.progress }, maxValue = { 1f }) }

/** At denser levels a screen reader goes by month; so many tiles would never end. */
private const val TILES_UP_TO = 80

/**
 * What the canvas draws, as nodes for accessibility services: the tiles, or only the months at dense levels. There are
 * none while no such service runs, since scrolling would have to keep them up.
 */
@Composable
internal fun GridNodes(
    state: GridState,
    selection: Selection,
    labels: Labels,
    notes: Map<Long, FoundNote>,
    onOpen: (Long) -> Unit,
    onMenu: ((MenuAt) -> Unit)?,
) {
    if (!accessibilityServiceRuns()) return
    val timeline = state.timeline ?: return
    val headings by remember(state) { derivedStateOf { state.stage()?.headings() ?: IntRange.EMPTY } }
    val tiles by remember(state) { derivedStateOf { state.stage()?.tiles() ?: IntRange.EMPTY } }
    Box(Modifier.fillMaxSize()) {
        ZoomNode(state)
        for (index in headings) {
            val month = timeline.months.getOrNull(index) ?: continue
            key(month.month) {
                HeadingNode(month, timeline.placedBy, labels, selection, state) {
                    val stage = state.stage()
                    if (stage == null || index >= stage.from.months.size) {
                        Rect.Zero
                    } else {
                        val top = stage.headingTop(index)
                        Rect(0f, top, state.viewport.width.toFloat(), top + stage.from.metrics.headingHeight)
                    }
                }
            }
        }
        if (tiles.count() > TILES_UP_TO) return@Box
        for (index in tiles) {
            if (index >= timeline.size) break
            val key = timeline.key(index)
            key(key) {
                val picked = selection.contains(timeline, index)
                val label =
                    remember(timeline, index, labels, notes) { labels.tile(timeline, index, notes[key]) }
                val pick = stringResource(if (picked) R.string.tile_deselect else R.string.tile_select)
                val open = stringResource(R.string.tile_open)
                val more = stringResource(R.string.more_actions)
                val place = {
                    val stage = state.stage()
                    if (stage == null || index >= stage.from.size) Rect.Zero else stage.rectOf(index)
                }
                Spacer(
                    Modifier
                        .placedAt(place)
                        .clearAndSetSemantics {
                            contentDescription = label
                            selected = picked
                            onClick(if (selection.isEmpty) open else pick) {
                                if (selection.isEmpty) onOpen(key) else selection.toggle(key)
                                true
                            }
                            onLongClick(pick) {
                                selection.toggle(key)
                                true
                            }
                            // With others picked it is the bar that has them.
                            if (onMenu != null && selection.isEmpty) {
                                customActions =
                                    listOf(
                                        CustomAccessibilityAction(more) {
                                            selection.toggle(key)
                                            onMenu(MenuAt(key, place().center))
                                            true
                                        },
                                    )
                            }
                        },
                )
            }
        }
    }
}

/** The level of the grid, which takes two fingers otherwise. */
@Composable
private fun ZoomNode(state: GridState) {
    val scope = rememberCoroutineScope()
    val name = stringResource(R.string.timeline)
    val larger = stringResource(R.string.timeline_zoom_in)
    val smaller = stringResource(R.string.timeline_zoom_out)
    Spacer(
        Modifier
            .placedAt {
                Rect(0f, state.viewport.top.toFloat(), state.viewport.width.toFloat(), state.viewport.top + 1f)
            }.clearAndSetSemantics {
                contentDescription = name
                customActions =
                    listOf(larger to -1, smaller to 1).map { (label, steps) ->
                        CustomAccessibilityAction(label) {
                            scope.launch { state.zoomBy(steps) }
                            true
                        }
                    }
            },
    )
}

@Composable
private fun HeadingNode(
    month: Month,
    placedBy: PlacedBy,
    labels: Labels,
    selection: Selection,
    state: GridState,
    bounds: () -> Rect,
) {
    val resources = LocalResources.current
    val name = labels.month(month.month)
    val range = month.first until month.first + month.count
    val select = resources.getString(R.string.timeline_select_month, name)
    val deselect = resources.getString(R.string.timeline_deselect_month, name)
    Spacer(
        Modifier.placedAt(bounds).clearAndSetSemantics {
            heading()
            contentDescription = "${labels.month(month.month, placedBy)}, ${labels.detail(month)}"
            val timeline = state.timeline ?: return@clearAndSetSemantics
            val all = !selection.isEmpty && range.all { it < timeline.size && selection.contains(timeline, it) }
            customActions =
                listOf(
                    CustomAccessibilityAction(if (all) deselect else select) {
                        selection.toggle(timeline, range)
                        true
                    },
                )
        },
    )
}

/** Lays what stands for something drawn where that is. */
internal fun Modifier.placedAt(bounds: () -> Rect) =
    layout { measurable, _ ->
        val rect = bounds()
        val placeable =
            measurable
                .measure(
                    Constraints
                        .fixed(rect.width.roundToInt().coerceAtLeast(0), rect.height.roundToInt().coerceAtLeast(0)),
                )
        layout(placeable.width, placeable.height) { placeable.place(rect.left.roundToInt(), rect.top.roundToInt()) }
    }

@Composable
internal fun accessibilityServiceRuns(): Boolean {
    val context = LocalContext.current
    val manager = remember(context) { context.getSystemService(AccessibilityManager::class.java) }
    var runs by remember(manager) { mutableStateOf(manager.isEnabled) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.AccessibilityStateChangeListener { runs = it }
        manager.addAccessibilityStateChangeListener(listener)
        onDispose { manager.removeAccessibilityStateChangeListener(listener) }
    }
    return runs
}
