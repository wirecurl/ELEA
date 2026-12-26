package elea.android.ui.photos.text

import android.graphics.Paint
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitLongPressOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.magnifier
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Matrix
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import elea.android.ui.theme.EleaTheme

/** How far beside a word a finger still means it. */
internal val TextSlack = 10.dp

/** The round part of a handle, and how far from its middle a finger still takes it. */
private val HandleRadius = 11.dp
private val HandleReach = 28.dp

/** As wide as each character is in the letters of the system, which are near enough to those in a photo. */
internal object SystemLetters : Letters {
    private val paint = Paint().apply { textSize = 100f }

    override fun reaches(text: String): FloatArray {
        val widths = FloatArray(text.length)
        paint.getTextWidths(text, widths)
        for (index in 1 until widths.size) widths[index] += widths[index - 1]
        return widths
    }
}

/** [point] of the screen on the photo at this place, in parts of its width. */
internal fun Rect.onPhoto(point: Offset): Offset = (point - topLeft) / width

/** The opposite of [onPhoto]. */
private fun Rect.onScreen(point: Offset): Offset = topLeft + point * width

private fun Rect.onScreen(area: Rect): Rect = Rect(onScreen(area.topLeft), area.size * width)

/** What holds all of these [areas], of which there is at least one. */
internal fun around(areas: List<Rect>) =
    Rect(areas.minOf { it.left }, areas.minOf { it.top }, areas.maxOf { it.right }, areas.maxOf { it.bottom })

/** Where the selection is on the screen while the photo is at [place]; null without one. */
internal fun TextSelection.boundsAt(place: Rect): Rect? {
    val spans =
        lines.indices.mapNotNull { index ->
            spanOf(index)?.let { (from, to) -> place.onScreen(lines[index].boundsOf(from, to)) }
        }
    return spans.takeIf { it.isNotEmpty() }?.let(::around)
}

/** One of the two handles, whose pointed corner is at the [foot] of the letters next to it. */
private class Handle(
    val place: TextPlace,
    /** The other end of the selection. */
    val fixed: TextPlace,
    val edge: TextEdge,
    val isLast: Boolean,
    val foot: Offset,
    val middle: Offset,
)

/** The two handles, or while a finger moves one of them, the other one. */
private fun TextSelection.handles(
    place: Rect,
    radius: Float,
): List<Handle> {
    val (from, to) = selected ?: return emptyList()
    val (first, last) = edges() ?: return emptyList()
    return listOf(Triple(from, to, first), Triple(to, from, last))
        .mapIndexed { index, (end, fixed, edge) ->
            val foot = place.onScreen(edge.line.onPhoto(Offset(edge.along, edge.line.height)))
            val outwards = edge.line.along * if (index == 0) -1f else 1f
            Handle(end, fixed, edge, isLast = index == 1, foot, foot + (outwards + edge.line.down) * radius)
        }.filter { !isHeld || it.place == fixed }
}

/** The middle of the letters at this edge. */
private fun TextEdge.onScreen(place: Rect): Offset = place.onScreen(line.onPhoto(Offset(along, line.height / 2)))

/**
 * The text and the [codes] of a photo at its [place] on the screen, in units of [selection]: with the rest of the photo
 * dimmed, to select and to open its links and codes. While not [isReadable] only the words that were searched for are
 * marked.
 */
@Composable
internal fun TextOnPhoto(
    selection: TextSelection,
    codes: List<PlacedCode>,
    place: () -> Rect,
    isReadable: Boolean,
    actions: TextActions,
    onCode: (String) -> Unit,
) {
    val colours = MaterialTheme.colorScheme
    val (found, edge) = EleaTheme.colors.let { it.found to it.markEdge }
    if (!isReadable) {
        Spacer(
            Modifier.fillMaxSize().drawBehind {
                eachLine(selection.lines, place()) { _, line, scale -> found(line, scale, found, edge) }
            },
        )
        return
    }
    val haptics = LocalHapticFeedback.current
    // The finger covers the letters it selects.
    val held = { selection.held?.let(place()::onScreen) }
    BackHandler(selection.selected != null, selection::clear)
    Box(
        Modifier
            .fillMaxSize()
            .pointerInput(selection) { awaitEachGesture { select(selection, place, haptics) } }
            .magnifier(
                sourceCenter = { held() ?: Offset.Unspecified },
                magnifierCenter = { held()?.let { it - Offset(0f, 64.dp.toPx()) } ?: Offset.Unspecified },
                zoom = 1.5f,
                size = DpSize(120.dp, 48.dp),
                cornerRadius = 24.dp,
                elevation = 4.dp,
            ),
    ) {
        Spacer(
            Modifier
                .fillMaxSize()
                .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                .drawBehind { veil(selection.lines + codes.map(PlacedCode::area), place(), colours.scrim) },
        )
        Spacer(
            Modifier.fillMaxSize().drawBehind {
                val at = place()
                eachLine(codes.map(PlacedCode::area), at) { _, code, scale -> code(code, scale, colours.primary, edge) }
                eachLine(selection.lines, at) { index, line, scale ->
                    links(line, scale, colours.primary)
                    found(line, scale, found, edge)
                    selection.spanOf(index)?.let { (from, to) ->
                        val area = Size(to - from, line.height) * scale
                        drawRect(colours.primary, Offset(from * scale, 0f), area, alpha = 0.45f)
                    }
                }
                handles(selection, at, colours.primary)
            },
        )
        TextRows(selection.lines, codes, boundsOf = { place().onScreen(it.bounds) }, actions, onCode)
    }
    TextToolbar(selection, bounds = { selection.boundsAt(place()) }, actions)
}

/**
 * One touch: on a handle it moves that end, letter by letter; held on a word it selects that and, moved on, more of them.
 * Everything else is left to the photo below.
 */
private suspend fun AwaitPointerEventScope.select(
    selection: TextSelection,
    place: () -> Rect,
    haptics: HapticFeedback,
) {
    val down = awaitFirstDown(requireUnconsumed = false)
    val at = place()
    val handle =
        selection
            .handles(at, HandleRadius.toPx())
            .minByOrNull { (it.middle - down.position).getDistance() }
            ?.takeIf { (it.middle - down.position).getDistance() <= HandleReach.toPx() }
    if (handle != null) {
        down.consume()
        // The finger stays as far from the letters as it took hold of the handle.
        val distance = handle.edge.onScreen(at) - down.position
        follow(selection, down, handle.fixed, haptics, { at.onPhoto(it + distance) }) {
            selection.selectTo(handle.fixed, it)
        }
        return
    }
    val word = selection.lines.wordAt(at.onPhoto(down.position), TextSlack.toPx() / at.width) ?: return
    val held = awaitLongPressOrCancellation(down.id) ?: return
    held.consume()
    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
    selection.selectWords(word)
    follow(selection, held, fixed = null, haptics, at::onPhoto) {
        selection.selectWords(word, it)
    }
}

/** Follows a [finger] that selects until it is gone. */
private suspend fun AwaitPointerEventScope.follow(
    selection: TextSelection,
    finger: PointerInputChange,
    fixed: TextPlace?,
    haptics: HapticFeedback,
    onPhoto: (Offset) -> Offset,
    select: (Offset) -> Unit,
) {
    selection.hold(onPhoto(finger.position), fixed)
    try {
        drag(finger.id) { change ->
            val point = onPhoto(change.position)
            val before = selection.selected
            select(point)
            if (selection.selected != before) haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            selection.hold(point, fixed)
            change.consume()
        }
        // It is no tap on the photo.
        currentEvent.changes.forEach { if (it.changedToUp()) it.consume() }
    } finally {
        selection.letGo()
    }
}

/**
 * Draws on each of the [lines] that is on the screen, in pixels along it and down from its upper edge, of which there
 * are so many in the width of the photo.
 */
private inline fun DrawScope.eachLine(
    lines: List<PlacedLine>,
    place: Rect,
    draw: DrawScope.(index: Int, line: PlacedLine, scale: Float) -> Unit,
) {
    val screen = Rect(Offset.Zero, size)
    val matrix = Matrix()
    lines.forEachIndexed { index, line ->
        if (!screen.overlaps(place.onScreen(line.bounds).inflate(line.height * place.width))) return@forEachIndexed
        withTransform({ transform(matrix.apply { turnTo(line, place.onScreen(line.start)) }) }) {
            draw(index, line, place.width)
        }
    }
}

/** Takes what is drawn along [line] and down from it to [start] on the screen. */
private fun Matrix.turnTo(
    line: PlacedLine,
    start: Offset,
) {
    reset()
    this[0, 0] = line.along.x
    this[0, 1] = line.along.y
    this[1, 0] = line.down.x
    this[1, 1] = line.down.y
    this[3, 0] = start.x
    this[3, 1] = start.y
}

/** Dims the photo but for these [lines], which shows where there is text. */
private fun DrawScope.veil(
    lines: List<PlacedLine>,
    place: Rect,
    colour: Color,
) {
    drawRect(colour, place.topLeft, place.size, alpha = 0.7f)
    eachLine(lines, place) { _, line, scale ->
        // A code is as high as many lines, and has a margin of its own.
        val air = if (line.words.isEmpty()) 0f else line.height * scale * 0.15f
        drawRoundRect(
            Color.Black,
            Offset(-air, -air),
            Size(line.width * scale + 2 * air, line.height * scale + 2 * air),
            CornerRadius(air),
            blendMode = BlendMode.Clear,
        )
    }
}

/** Marks the words that were searched for, with an edge that sets the mark off from any photo. */
private fun DrawScope.found(
    line: PlacedLine,
    scale: Float,
    colour: Color,
    edge: Color,
) {
    val outline = 1.5.dp.toPx()
    for (word in line.words) {
        if (!word.isFound) continue
        val area = Rect(Offset(word.left, 0f) * scale, Size(word.width, line.height) * scale)
        val corner = CornerRadius(2.dp.toPx())
        area.inflate(outline).let { drawRoundRect(edge, it.topLeft, it.size, corner, Stroke(outline + 2.dp.toPx())) }
        area.inflate(outline / 2).let { drawRoundRect(colour, it.topLeft, it.size, corner, Stroke(outline)) }
        drawRect(colour, area.topLeft, area.size, alpha = 0.3f)
    }
}

/** Frames a [code], which a tap opens; the [edge] sets it off from any photo. */
private fun DrawScope.code(
    code: PlacedLine,
    scale: Float,
    colour: Color,
    edge: Color,
) {
    val outline = 3.dp.toPx()
    val area = Rect(Offset.Zero, Size(code.width, code.height) * scale).inflate(outline / 2)
    val corner = CornerRadius(6.dp.toPx())
    drawRoundRect(edge, area.topLeft, area.size, corner, Stroke(outline + 2.dp.toPx()))
    drawRoundRect(colour, area.topLeft, area.size, corner, Stroke(outline))
}

private fun DrawScope.links(
    line: PlacedLine,
    scale: Float,
    colour: Color,
) {
    for (link in line.links) {
        val from = line.words[link.words.first].left * scale
        val width = line.words[link.words.last].right * scale - from
        drawRect(colour, Offset(from, 0f), Size(width, line.height * scale), alpha = 0.2f)
        drawRect(colour, Offset(from, line.height * scale), Size(width, 2.dp.toPx()))
    }
}

/** The handles as Android has them, hanging from the feet of the letters. */
private fun DrawScope.handles(
    selection: TextSelection,
    place: Rect,
    colour: Color,
) {
    val radius = HandleRadius.toPx()
    val round = CornerRadius(radius)
    val matrix = Matrix()
    for (handle in selection.handles(place, radius)) {
        val shape =
            RoundRect(
                Rect(Offset(if (handle.isLast) 0f else -2 * radius, 0f), Size(2 * radius, 2 * radius)),
                topLeft = if (handle.isLast) CornerRadius.Zero else round,
                topRight = if (handle.isLast) round else CornerRadius.Zero,
                bottomRight = round,
                bottomLeft = round,
            )
        withTransform({ transform(matrix.apply { turnTo(handle.edge.line, handle.foot) }) }) {
            drawPath(Path().apply { addRoundRect(shape) }, colour)
        }
    }
}
