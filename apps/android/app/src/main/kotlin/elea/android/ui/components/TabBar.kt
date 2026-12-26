package elea.android.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import elea.android.R
import elea.android.ui.theme.Motion
import kotlin.math.abs

data class TabItem(
    val label: String,
    @DrawableRes val icon: Int,
    /** How much there is behind it that the user has not seen yet. */
    val news: Int = 0,
)

private val BarPadding = 6.dp

private val SmallestName = 9.sp

/** How far above or below the bar a sliding finger still chooses a tab. */
private val SlideReach = 48.dp

/**
 * Tabs in a pill of glass that floats over the content. The current one is inverted and alone shows its name. A tap
 * opens a tab; so does holding the bar, sliding along it and letting go over the tab, unless the finger has left the
 * bar by then.
 */
@Composable
fun TabBar(
    tabs: List<TabItem>,
    selected: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val haptics = LocalHapticFeedback.current
    val select by rememberUpdatedState(onSelect)
    val spans = remember(tabs.size) { mutableStateListOf(*Array(tabs.size) { 0f..0f }) }
    // The tab under a sliding finger; it shows as the open one.
    var hovered by remember { mutableStateOf<Int?>(null) }

    Row(
        modifier
            .floatingGlass()
            .pointerInput(tabs.size) {
                val inset = BarPadding.toPx()
                val reach = SlideReach.toPx()
                awaitEachGesture {
                    // Seen before the tabs see it: until the finger slides, the gesture is a tap and theirs.
                    val down = awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial)
                    var sliding = false
                    try {
                        while (true) {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            val finger = event.changes.firstOrNull { it.id == down.id } ?: break
                            val moved = abs(finger.position.x - down.position.x) > viewConfiguration.touchSlop
                            sliding = sliding || (finger.pressed && moved)
                            if (sliding) {
                                finger.consume()
                                if (!finger.pressed) {
                                    hovered?.let {
                                        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                                        select(it)
                                    }
                                    break
                                }
                                val onBar = finger.position.y in -reach..size.height + reach
                                val tab = if (onBar) nearest(finger.position.x - inset, spans) else null
                                if (tab != null && tab != hovered) {
                                    haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                                }
                                hovered = tab
                            }
                            if (!finger.pressed) break
                        }
                    } finally {
                        hovered = null
                    }
                }
            }.padding(BarPadding)
            .selectableGroup(),
        Arrangement.spacedBy(2.dp),
        Alignment.CenterVertically,
    ) {
        tabs.forEachIndexed { index, tab ->
            Tab(
                tab,
                selected = index == selected,
                shown = index == (hovered ?: selected),
                onClick = { onSelect(index) },
                Modifier.onPlaced { spans[index] = it.boundsInParent().run { left..right } },
            )
        }
    }
}

/** [shown] draws the tab as the open one, which it may only become. */
@Composable
private fun RowScope.Tab(
    tab: TabItem,
    selected: Boolean,
    shown: Boolean,
    onClick: () -> Unit,
    modifier: Modifier,
) {
    val (ground, content) = colorsOfTab(shown)
    Row(
        // On a narrow screen the name gives way, not a tab, which is called by it all the same.
        (if (shown) Modifier.weight(1f, fill = false) else Modifier)
            .then(modifier)
            .clip(CircleShape)
            .background(ground)
            .selectable(selected, role = Role.Tab, onClick = onClick)
            .semantics { contentDescription = tab.label }
            .animateContentSize(Motion.control())
            .defaultMinSize(minWidth = 48.dp, minHeight = 48.dp)
            .padding(horizontal = if (shown) 16.dp else 13.dp),
        Arrangement.Center,
        Alignment.CenterVertically,
    ) {
        BadgedBox({ if (tab.news > 0) NewsBadge(tab.news) }) {
            EleaIcon(tab.icon, null, tint = content)
        }
        if (shown) Name(tab.label, content)
    }
}

/** The ground of a tab and what is on it. */
@Composable
private fun colorsOfTab(shown: Boolean): Pair<Color, Color> {
    val colors = MaterialTheme.colorScheme
    val ground by animateColorAsState(
        if (shown) colors.onSurface else colors.onSurface.copy(alpha = 0f),
        Motion.control(),
        label = "ground",
    )
    val content by animateColorAsState(
        if (shown) colors.surface else colors.onSurfaceVariant,
        Motion.control(),
        label = "content",
    )
    return ground to content
}

/** The tabs of a [TabBar] below each other where there is little width: a finger that holds one is shown its name. */
@Composable
internal fun TabRail(
    tabs: List<TabItem>,
    selected: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) = Column(
    modifier.floatingGlass().padding(4.dp).selectableGroup(),
    Arrangement.spacedBy(2.dp),
) {
    tabs.forEachIndexed { index, tab ->
        val isSelected = index == selected
        val (ground, content) = colorsOfTab(isSelected)
        Named(tab.label) {
            Box(
                Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .background(ground)
                    .selectable(isSelected, role = Role.Tab, onClick = { onSelect(index) })
                    .semantics { contentDescription = tab.label },
                Alignment.Center,
            ) { EleaIcon(tab.icon, null, tint = content) }
        }
    }
}

/** As large as there is room for, and nothing at all rather than a part of it. */
@Composable
private fun Name(
    label: String,
    color: Color,
) {
    val style = MaterialTheme.typography.labelLarge
    val measurer = rememberTextMeasurer()
    Text(
        label,
        Modifier
            .clearAndSetSemantics {}
            .layout { name, room ->
                val gap = 8.dp.roundToPx()
                val left = room.maxWidth - gap
                if (measurer.measure(label, style.copy(fontSize = SmallestName), maxLines = 1).size.width > left) {
                    return@layout layout(0, 0) {}
                }
                val placeable = name.measure(room.copy(minWidth = 0, maxWidth = left))
                layout(gap + placeable.width, placeable.height) { placeable.placeRelative(gap, 0) }
            },
        color = color,
        autoSize = TextAutoSize.StepBased(minFontSize = SmallestName, maxFontSize = 14.sp),
        maxLines = 1,
        style = style,
    )
}

/** Counts what is [news], which is more than none. */
@Composable
internal fun NewsBadge(news: Int) {
    val text = pluralStringResource(R.plurals.news, news, news)
    Badge(Modifier.semantics { contentDescription = text }) {
        Text(if (news > 99) "99+" else "$news", Modifier.clearAndSetSemantics {})
    }
}

/** The tab at [x], or the one closest to it: beyond the ends of the bar the outer ones stay chosen. */
internal fun nearest(
    x: Float,
    spans: List<ClosedFloatingPointRange<Float>>,
): Int? = spans.indices.minByOrNull { spans[it].distanceTo(x) }

private fun ClosedFloatingPointRange<Float>.distanceTo(x: Float) = maxOf(start - x, x - endInclusive, 0f)
