package elea.android.widget

import elea.store.Glimpse
import elea.store.Highlight
import elea.store.Library
import elea.store.Memory
import java.time.LocalDate
import java.time.ZonedDateTime
import kotlin.math.sqrt

/** What the widget shows. */
internal sealed interface WidgetContent {
    data object SignedOut : WidgetContent

    data object Empty : WidgetContent

    /** The [memories] of a [day], in turn. */
    data class OfDay(
        val library: Library,
        val day: LocalDate,
        val memories: List<Memory>,
    ) : WidgetContent

    data class Instead(
        val library: Library,
        val highlight: Highlight,
    ) : WidgetContent
}

/** More would not get their turn before somebody looks away, and all of them share the room Android has for pictures. */
private const val MOST_MEMORIES = 6

internal fun contentOf(
    library: Library,
    day: LocalDate,
    glimpse: Glimpse,
): WidgetContent {
    val highlight = glimpse.instead
    return when {
        glimpse.memories.isNotEmpty() -> WidgetContent.OfDay(library, day, glimpse.memories.take(MOST_MEMORIES))
        highlight != null -> WidgetContent.Instead(library, highlight)
        else -> WidgetContent.Empty
    }
}

/** Width and height in pixels. */
internal data class PictureSize(
    val width: Int,
    val height: Int,
)

/**
 * The size of each of [count] pictures for a widget of [widget], smaller where all of them together would take more
 * than two thirds of what Android allows, which is one and a half times the pixels of the [screen].
 */
internal fun pictureSize(
    widget: PictureSize,
    screen: PictureSize,
    count: Int,
): PictureSize {
    val most = screen.width.toDouble() * screen.height / count
    val scale = sqrt(most / (widget.width.toDouble() * widget.height)).coerceAtMost(1.0)

    fun scaled(side: Int) = (side * scale).toInt().coerceAtLeast(1)
    return PictureSize(scaled(widget.width), scaled(widget.height))
}

/** When the day after that of [now] begins, which is not at midnight everywhere. */
internal fun nextDay(now: ZonedDateTime): ZonedDateTime = now.toLocalDate().plusDays(1).atStartOfDay(now.zone)
