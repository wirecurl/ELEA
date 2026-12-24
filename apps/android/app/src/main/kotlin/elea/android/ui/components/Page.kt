package elea.android.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.theme.EleaTheme
import elea.android.ui.theme.Motion

/** How far the content of a page is scrolled, in pixels from its top. Any scrolling content can say so. */
fun interface PageScroll {
    fun offset(): Int
}

fun ScrollState.pageScroll() = PageScroll { value }

fun LazyListState.pageScroll() =
    PageScroll {
        // The first visible item is no measure: an item counts as gone while it still shows under the title.
        val first = layoutInfo.visibleItemsInfo.firstOrNull()
        if (first == null || first.index == 0) -(first?.offset ?: 0) else Int.MAX_VALUE
    }

fun LazyGridState.pageScroll() =
    PageScroll {
        val first = layoutInfo.visibleItemsInfo.firstOrNull()
        if (first == null || first.index == 0) -(first?.offset?.y ?: 0) else Int.MAX_VALUE
    }

/** What the floating tab bar covers at the bottom of the window. */
val LocalTabBarHeight = compositionLocalOf { 0.dp }

/** The height of a page's bar below the status bar, unless the text is very large. */
private val BarHeight = 56.dp

/** Below this, as on a phone held sideways, a title below the back button would take the room of the content. */
private val LowWindow = 480.dp

/**
 * A page whose [content] runs edge to edge under a big title, which scrolls away with it, and a compact bar of glass,
 * which takes over from there. The content gets what the title and the bars cover as padding: a list takes it as its
 * content padding, other content as it needs. With [onBack] the page lies above another one, and its bar stays; in a
 * low window, or when the page is [compact], it holds the title from the start. A [header] belongs to the title and
 * scrolls away with it.
 *
 * Once the content is scrolled, the bar says what is [inView]: in place of the title on the page of a tab, which the
 * tab bar names already, and below it on any other.
 */
@Composable
fun Page(
    title: String,
    scroll: PageScroll,
    modifier: Modifier = Modifier,
    onBack: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    inView: () -> String? = { null },
    compact: Boolean = false,
    header: @Composable () -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) {
    val height =
        with(LocalDensity.current) {
            LocalWindowInfo.current.containerSize.height
                .toDp()
        }
    val titleInBar = onBack != null && (compact || height < LowWindow)
    Box(modifier.fillMaxSize()) {
        Scaffold(
            Modifier.glassSource(),
            topBar = {
                Column(Modifier.scrollsAway(scroll)) {
                    if (titleInBar) {
                        Spacer(Modifier.windowInsetsPadding(BarInsets).height(BarHeight))
                    } else {
                        BigTitle(
                            title,
                            below = if (onBack == null) 20.dp else BarHeight,
                            if (onBack == null) actions else null,
                        )
                    }
                    header()
                }
            },
            contentWindowInsets = WindowInsets(0),
        ) { covered ->
            val direction = LocalLayoutDirection.current
            val window = WindowInsets.safeDrawing.asPaddingValues()
            // Only the pages of the tabs have the tab bar above them.
            val tabBar = if (onBack == null) LocalTabBarHeight.current else 0.dp
            content(
                PaddingValues(
                    start = window.calculateStartPadding(direction),
                    top = covered.calculateTopPadding(),
                    end = window.calculateEndPadding(direction),
                    bottom = window.calculateBottomPadding().coerceAtLeast(tabBar) + 16.dp,
                ),
            )
        }
        // The title is gone as soon as the bar covers most of it.
        val titleGone = scroll.isBeyond(36.dp)
        val seen by remember(inView) { derivedStateOf(inView) }
        if (onBack == null) {
            AnimatedVisibility(
                visible = titleGone,
                enter = fadeIn(Motion.control()) + slideInVertically(Motion.control()) { -it / 3 },
                exit = fadeOut(Motion.control()) + slideOutVertically(Motion.control()) { -it / 3 },
            ) {
                CompactBar(seen ?: title, null, showTitle = true, frosted = true, actions = actions)
            }
        } else {
            CompactBar(
                title,
                seen.takeIf { titleGone },
                showTitle = titleInBar || titleGone,
                frosted = scroll.isBeyond(2.dp),
                { BackButton(onBack) },
                actions,
            )
        }
    }
}

@Composable
private fun PageScroll.isBeyond(distance: Dp): Boolean {
    val pixels = with(LocalDensity.current) { distance.roundToPx() }
    val beyond by remember(this, pixels) { derivedStateOf { offset() > pixels } }
    return beyond
}

/** Moves what is drawn above the content with it. */
private fun Modifier.scrollsAway(scroll: PageScroll): Modifier =
    // It is read before the content.
    semantics {
        isTraversalGroup = true
        traversalIndex = -1f
    }.graphicsLayer {
        val height = size.height.toInt()
        translationY = -scroll.offset().coerceIn(-height, height).toFloat()
    }

@Composable
private fun BigTitle(
    title: String,
    below: Dp,
    actions: (@Composable RowScope.() -> Unit)?,
) {
    Row(
        Modifier
            .windowInsetsPadding(BarInsets)
            .padding(start = 20.dp, top = below, end = 8.dp, bottom = 12.dp)
            // Actions that come and go must not move what is below.
            .heightIn(min = if (actions == null) 0.dp else 48.dp)
            .fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            Modifier.weight(1f).semantics { heading() },
            style = MaterialTheme.typography.headlineLarge,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        actions?.invoke(this)
    }
}

@Composable
private fun CompactBar(
    title: String,
    detail: String?,
    showTitle: Boolean,
    frosted: Boolean,
    navigation: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit,
) {
    Box {
        AnimatedVisibility(frosted, Modifier.matchParentSize(), enter = fadeIn(), exit = fadeOut()) {
            Box(Modifier.fillMaxSize().glass(EleaTheme.colors.frosted))
        }
        Row(
            Modifier
                .windowInsetsPadding(BarInsets)
                .heightIn(min = BarHeight)
                .padding(horizontal = 4.dp)
                .fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            navigation()
            Box(Modifier.weight(1f).padding(start = 16.dp).padding(end = 4.dp)) {
                androidx.compose.animation.AnimatedVisibility(showTitle, enter = fadeIn(), exit = fadeOut()) {
                    Column {
                        Text(
                            title,
                            style = MaterialTheme.typography.run { if (detail == null) titleLarge else titleMedium },
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (detail != null) {
                            Text(
                                detail,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
            actions()
        }
    }
}

@Composable
private fun BackButton(onBack: () -> Unit) =
    IconAction(R.drawable.lucide_arrow_left, stringResource(R.string.back), onClick = onBack)

/** How far down the window the bar of a [Page] reaches. */
@Composable
fun pageBarBottom(): Dp = WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding() + BarHeight

private val BarInsets
    @Composable get() = WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)
