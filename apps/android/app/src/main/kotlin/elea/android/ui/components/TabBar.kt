package elea.android.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.unit.Dp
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

/** What a finger finds at least. */
private val TabSide = 48.dp

private val BarPadding = 6.dp
private val TabGap = 2.dp

/** That of tabs that have no room to spare. */
private val TightPadding = 4.dp

/** Beside its icon a tab has this much on both sides, the open one more. */
private val TabPadding = 13.dp
private val OpenTabPadding = 16.dp

/** What the longest name of a tab takes in its smallest letters. */
private val NameRoom = 56.dp

private val SmallestName = 9.sp

/** How far above or below the bar a sliding finger still chooses a tab. */
private val SlideReach = 48.dp

/** How a [TabBar] stands in some width. */
internal enum class TabRoom {
    AMPLE,

    /** Without any between the tabs. */
    TIGHT,

    /** There is too little even for that. */
    NONE,
}

/** What room so [many] tabs have in this [width]. */
internal fun tabRoomIn(
    width: Dp,
    many: Int,
): TabRoom {
    val others = (IconSize + TabPadding * 2 + TabGap) * (many - 1)
    return when {
        width >= others + BarPadding * 2 + IconSize + OpenTabPadding * 2 + NameRoom -> TabRoom.AMPLE
        width >= TabSide * many + TightPadding * 2 -> TabRoom.TIGHT
        else -> TabRoom.NONE
    }
}

/** How high a [TabRail] of so [many] tabs is. */
internal fun railHeightOf(many: Int): Dp = TabSide * many + TabGap * (many - 1) + TightPadding * 2

/**
 * Tabs in a pill of glass that floats over the content. The current one is inverted and alone shows its name. A tap
 * opens a tab; so does holding the bar, sliding along it and letting go over the tab, unless the finger has left the
 * bar by then. Where it [is tight][isTight] a finger that holds a tab is shown its name.
 */
@Composable
fun TabBar(
    tabs: List<TabItem>,
    selected: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    isTight: Boolean = false,
) {
    val padding = if (isTight) TightPadding else BarPadding
    val haptics = LocalHapticFeedback.current
    val select by rememberUpdatedState(onSelect)
    val spans = remember(tabs.size) { mutableStateListOf(*Array(tabs.size) { 0f..0f }) }
    // The tab under a sliding finger; it shows as the open one.
    var hovered by remember { mutableStateOf<Int?>(null) }

    Row(
        modifier
            .floatingGlass()
            .pointerInput(tabs.size, padding) {
                val inset = padding.toPx()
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
            }.padding(padding)
            .selectableGroup(),
        Arrangement.spacedBy(if (isTight) 0.dp else TabGap),
        Alignment.CenterVertically,
    ) {
        tabs.forEachIndexed { index, tab ->
            val isShown = index == (hovered ?: selected)
            // On a narrow screen the name gives way, not a tab, which is called by it all the same.
            val room = if (isShown) Modifier.weight(1f, fill = false) else Modifier
            val place = room.onPlaced { spans[index] = it.boundsInParent().run { left..right } }
            if (isTight) {
                val side = (TabSide - IconSize) / 2
                // The row does not see a modifier of what is named.
                Box(place) { Named(tab.label) { Tab(tab, index == selected, isShown, { onSelect(index) }, side) } }
            } else {
                val side = if (isShown) OpenTabPadding else TabPadding
                Tab(tab, index == selected, isShown, { onSelect(index) }, side, place)
            }
        }
    }
}

/** [shown] draws the tab as the open one, which it may only become; its icon is so far from its [side]. */
@Composable
private fun Tab(
    tab: TabItem,
    selected: Boolean,
    shown: Boolean,
    onClick: () -> Unit,
    side: Dp,
    modifier: Modifier = Modifier,
) {
    val (ground, content) = colorsOfTab(shown)
    Row(
        modifier
            .clip(CircleShape)
            .background(ground)
            .selectable(selected, role = Role.Tab, onClick = onClick)
            .semantics { contentDescription = tab.label }
            .animateContentSize(Motion.control())
            .defaultMinSize(minWidth = TabSide, minHeight = TabSide)
            .padding(horizontal = side),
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
    modifier
        .floatingGlass()
        .verticalScroll(rememberScrollState())
        .padding(TightPadding)
        .selectableGroup(),
    Arrangement.spacedBy(TabGap),
) { Icons(tabs, selected, onSelect) }

/** The tabs of a [TabBar] that has too little room even for their icons. The open one is always all in sight. */
@Composable
internal fun ScrollingTabs(
    tabs: List<TabItem>,
    selected: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) = Row(
    modifier
        .floatingGlass()
        .horizontalScroll(rememberScrollState())
        .padding(TightPadding)
        .selectableGroup(),
    Arrangement.spacedBy(TabGap),
) { Icons(tabs, selected, onSelect) }

@Composable
private fun Icons(
    tabs: List<TabItem>,
    selected: Int,
    onSelect: (Int) -> Unit,
) = tabs.forEachIndexed { index, tab ->
    val isSelected = index == selected
    val (ground, content) = colorsOfTab(isSelected)
    val place = remember { BringIntoViewRequester() }
    LaunchedEffect(isSelected) { if (isSelected) place.bringIntoView() }
    Named(tab.label, Modifier.bringIntoViewRequester(place)) {
        Box(
            Modifier
                .size(TabSide)
                .clip(CircleShape)
                .background(ground)
                .selectable(isSelected, role = Role.Tab, onClick = { onSelect(index) })
                .semantics { contentDescription = tab.label },
            Alignment.Center,
        ) { EleaIcon(tab.icon, null, tint = content) }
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
