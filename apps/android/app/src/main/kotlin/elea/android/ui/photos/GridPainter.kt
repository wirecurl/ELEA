package elea.android.ui.photos

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.util.LruCache
import androidx.annotation.DrawableRes
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Typography
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.core.graphics.createBitmap
import elea.android.R
import elea.store.Timeline
import kotlin.math.roundToInt

/** Cells at least this large show the blurred placeholder; smaller ones its colour. */
private val BLURRED_FROM = 40.dp

/** Cells at least this large have room for badges, and for the circle that tells what is picked. */
private val MARKED_FROM = 56.dp

/** What lies over a photo is dark with white on it in both themes, since it is the photo it has to stand out from. */
internal val Scrim = Color.Black.copy(alpha = 0.55f)
internal val OnScrim = Color.White

/**
 * Draws the grid straight onto a canvas. A library shows hundreds of tiles at once at the dense levels, too many for
 * one node each.
 */
internal class GridPainter(
    context: Context,
    private val density: Density,
    private val measurer: TextMeasurer,
    private val labels: Labels,
    private val colours: ColorScheme,
    typography: Typography,
    found: Color,
) {
    private val title = typography.titleMedium.copy(color = colours.onBackground, fontWeight = FontWeight.SemiBold)
    private val detail = typography.bodySmall.copy(color = colours.onSurfaceVariant)
    private val badge = typography.labelSmall.copy(color = OnScrim, fontWeight = FontWeight.SemiBold)

    private val marker = badge.toSpanStyle().copy(color = found, fontWeight = FontWeight.Bold)

    private val heart = icon(context, R.drawable.lucide_heart_filled, 16, OnScrim)
    private val heartShadow = icon(context, R.drawable.lucide_heart_filled, 16, Scrim)
    private val local = icon(context, R.drawable.lucide_cloud_off, 16, OnScrim)
    private val localShadow = icon(context, R.drawable.lucide_cloud_off, 16, Scrim)
    private val live = icon(context, R.drawable.lucide_circle_dot_dashed, 16, OnScrim)
    private val liveShadow = icon(context, R.drawable.lucide_circle_dot_dashed, 16, Scrim)
    private val stack = icon(context, R.drawable.lucide_layers_2, 12, OnScrim)
    private val shared = icon(context, R.drawable.lucide_users, 16, OnScrim)
    private val sharedShadow = icon(context, R.drawable.lucide_users, 16, Scrim)
    private val check = icon(context, R.drawable.lucide_check, 16, colours.onPrimary)

    private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)
    private val plain = Paint()
    private val empty = colours.surfaceContainerHigh.toArgb()
    private val source = android.graphics.Rect()
    private val target = RectF()

    private val placeholders = Placeholders()
    private val texts = LruCache<String, TextLayoutResult>(200)
    private val founds = LruCache<Pair<FoundNote, Int>, List<TextLayoutResult>>(200)

    private fun icon(
        context: Context,
        @DrawableRes id: Int,
        size: Int,
        colour: Color,
    ): Bitmap {
        val pixels = with(density) { size.dp.roundToPx() }
        val bitmap = createBitmap(pixels, pixels)
        val drawable = checkNotNull(context.getDrawable(id)).mutate()
        drawable.setTint(colour.toArgb())
        drawable.setBounds(0, 0, pixels, pixels)
        drawable.draw(Canvas(bitmap))
        return bitmap
    }

    private fun text(
        text: String,
        style: TextStyle,
        width: Int = Constraints.Infinity,
        lines: Int = 1,
    ): TextLayoutResult {
        val key = "$text/${style.fontSize}/$width/$lines"
        return texts[key] ?: measurer
            .measure(text, style, TextOverflow.Ellipsis, maxLines = lines, constraints = Constraints(maxWidth = width))
            .also { texts.put(key, it) }
    }

    fun DrawScope.draw(
        stage: Stage,
        timeline: Timeline,
        images: ImageLoader<Bitmap>,
        selection: Selection,
        absent: Long?,
        marksShared: Boolean,
        notes: Map<Long, FoundNote>,
    ) {
        val cell = stage.cell()
        val selecting = !selection.isEmpty
        for (index in stage.tiles()) {
            val rect = stage.rectOf(index)
            if (rect.bottom <= 0 || rect.top >= size.height) continue
            // It is out in the viewer, and its place empty until it comes back.
            if (timeline.key(index) == absent) continue
            tile(rect, timeline, index, images, blurred = cell >= BLURRED_FROM.toPx())
            val selected = selecting && selection.contains(timeline, index)
            if (selected) selected(rect)
            if (cell < MARKED_FROM.toPx()) continue
            if (selecting) circle(Offset(rect.left + INSET.toPx(), rect.top + INSET.toPx()), selected, over = true)
            topBadges(rect, timeline, index, marksShared, selecting)
            val expiry = timeline.expiry(index)?.let(labels::expiry).orEmpty()
            val note = notes[timeline.key(index)]
            when {
                note != null -> found(rect, note)
                expiry.isEmpty() -> badges(rect, timeline, index)
                else -> note(rect, expiry)
            }
        }
        headings(stage, timeline, selection, selecting)
    }

    private fun DrawScope.tile(
        rect: Rect,
        timeline: Timeline,
        index: Int,
        images: ImageLoader<Bitmap>,
        blurred: Boolean,
    ) {
        val canvas = drawContext.canvas.nativeCanvas
        target.set(rect.left, rect.top, rect.right, rect.bottom)
        val image = images[timeline.key(index)] ?: if (blurred) placeholders[timeline, index] else null
        if (image == null) {
            plain.color = timeline.thumbhash(index)?.let(::thumbhashColour) ?: empty
            canvas.drawRect(target, plain)
            return
        }
        // The middle of the image in the shape of the tile.
        val shape = rect.width / rect.height
        val width = minOf(image.width.toFloat(), image.height * shape)
        val height = minOf(image.height.toFloat(), image.width / shape)
        val left = ((image.width - width) / 2).roundToInt()
        val top = ((image.height - height) / 2).roundToInt()
        source.set(left, top, image.width - left, image.height - top)
        canvas.drawBitmap(image, source, target, smooth)
    }

    private fun DrawScope.selected(rect: Rect) {
        val line = minOf(3.dp.toPx(), rect.width / 8)
        drawRect(colours.primary, rect.topLeft, rect.size, alpha = 0.2f)
        drawRect(
            colours.primary,
            rect.topLeft + Offset(line / 2, line / 2),
            Size(rect.width - line, rect.height - line),
            style = Stroke(line),
        )
    }

    /** The circle that shows whether something is picked, [over] a photo or on the page. */
    private fun DrawScope.circle(
        topLeft: Offset,
        selected: Boolean,
        over: Boolean,
    ) {
        val radius = CIRCLE.toPx() / 2
        val line = 2.dp.toPx()
        val centre = topLeft + Offset(radius, radius)
        if (selected) {
            drawCircle(colours.primary, radius, centre)
            val inset = (CIRCLE.toPx() - check.width) / 2
            drawContext.canvas.nativeCanvas.drawBitmap(check, topLeft.x + inset, topLeft.y + inset, null)
            return
        }
        if (over) drawCircle(Scrim, radius, centre, alpha = 0.5f)
        drawCircle(if (over) OnScrim else colours.onSurfaceVariant, radius - line / 2, centre, style = Stroke(line))
    }

    /** How many photos it stands for, whether it is shared and has a RAW, from the right as far as there is room. */
    private fun DrawScope.topBadges(
        rect: Rect,
        timeline: Timeline,
        index: Int,
        marksShared: Boolean,
        selecting: Boolean,
    ) {
        val top = rect.top + INSET.toPx()
        val least = rect.left + INSET.toPx() + if (selecting) CIRCLE.toPx() + BETWEEN.toPx() else 0f
        var right = rect.right - INSET.toPx()

        fun place(
            width: Float,
            draw: (Float) -> Unit,
        ) {
            if (right - width < least) return
            draw(right - width)
            right -= width + BETWEEN.toPx()
        }
        val photos = timeline.photos(index)
        if (photos > 1) {
            val count = text(labels.number(photos), badge)
            place(plateOf(count, stack).width) { plate(Offset(it, top), count, stack) }
        }
        if (marksShared && timeline.isShared(index)) {
            place(shared.width.toFloat()) { mark(it, top + shared.height, shared, sharedShadow) }
        }
        if (timeline.isRaw(index)) {
            val raw = text(labels.raw, badge)
            place(plateOf(raw).width) { plate(Offset(it, top), raw) }
        }
    }

    private fun DrawScope.plateOf(
        text: TextLayoutResult,
        icon: Bitmap? = null,
    ) = Size(
        text.size.width + 8.dp.toPx() + (icon?.let { it.width + 2.dp.toPx() } ?: 0f),
        text.size.height + 2.dp.toPx(),
    )

    /** A few characters on a dark plate, behind their [icon] if they have one. */
    private fun DrawScope.plate(
        topLeft: Offset,
        text: TextLayoutResult,
        icon: Bitmap? = null,
    ) {
        val size = plateOf(text, icon)
        drawRoundRect(Scrim, topLeft, size, CornerRadius(4.dp.toPx()))
        val left = topLeft.x + 4.dp.toPx()
        if (icon != null) {
            val top = topLeft.y + (size.height - icon.height) / 2
            drawContext.canvas.nativeCanvas.drawBitmap(icon, left, top, null)
        }
        drawText(
            text,
            topLeft = Offset(topLeft.x + size.width - 4.dp.toPx() - text.size.width, topLeft.y + 1.dp.toPx()),
        )
    }

    /**
     * What the trash says of a photo, in place of what is at its foot elsewhere. Large text wraps on a narrow tile, and
     * the last of [notes] go where that leaves no room for them.
     */
    private fun DrawScope.note(
        rect: Rect,
        notes: List<String>,
    ) {
        val inset = INSET.toPx()
        val width = (rect.width - 2 * inset).toInt()
        var room = rect.height - 2 * inset
        val texts =
            notes.mapNotNull { note ->
                listOf(2, 1)
                    .map { text(note, badge, width, lines = it) }
                    .firstOrNull { it.size.height <= room }
                    ?.also { room -= it.size.height }
            }
        var top = rect.bottom - inset - texts.sumOf { it.size.height }
        shade(rect, top)
        for (text in texts) {
            drawText(text, topLeft = Offset(rect.left + inset, top))
            top += text.size.height
        }
    }

    /** Darkens the foot of a tile below [top], and fades out above it. */
    private fun DrawScope.shade(
        rect: Rect,
        top: Float,
    ) {
        val from = (top - 2 * INSET.toPx()).coerceAtLeast(rect.top)
        drawRect(
            Brush.verticalGradient(listOf(Color.Transparent, Scrim), startY = from, endY = rect.bottom),
            Offset(rect.left, from),
            Size(rect.width, rect.bottom - from),
        )
    }

    /** By which text it was found, in place of what is at its foot elsewhere. */
    private fun DrawScope.found(
        rect: Rect,
        note: FoundNote,
    ) {
        val inset = INSET.toPx()
        val parts = laid(note, (rect.width - 2 * inset).toInt())
        val height = parts.maxOf { it.size.height }
        if (height > rect.height - 2 * inset) return
        val top = rect.bottom - inset - height
        shade(rect, top)
        var left = rect.left + inset
        for (part in parts) {
            drawText(part, topLeft = Offset(left, top))
            left += part.size.width
        }
    }

    /**
     * The parts of a [note] in one row of this [width]: what stands around the words found makes room for them, where
     * they are from last.
     */
    private fun laid(
        note: FoundNote,
        width: Int,
    ): List<TextLayoutResult> {
        founds[note to width]?.let { return it }

        fun measured(
            part: AnnotatedString,
            room: Int = Constraints.Infinity,
            overflow: TextOverflow = TextOverflow.Ellipsis,
        ) = measurer.measure(
            part,
            badge,
            overflow,
            softWrap = false,
            maxLines = 1,
            constraints = Constraints(maxWidth = room),
        )

        val (source, before, words, after) = note.parts(marker)
        val found = measured(words, width)
        val name = measured(source, width - found.size.width)
        val room = width - found.size.width - name.size.width
        val lead = measured(before).size.width
        val scale = (room.toFloat() / (lead + measured(after).size.width).coerceAtLeast(1)).coerceAtMost(1f)
        val space = (lead * scale).toInt()
        // Less than the dots that stand for it would show only a part of these.
        val fits = scale == 1f || space >= measured(AnnotatedString("…")).size.width
        val start = if (fits) measured(before, space, TextOverflow.StartEllipsis) else measured(AnnotatedString(""))
        return listOf(name, start, found, measured(after, room - start.size.width))
            .also { founds.put(note to width, it) }
    }

    private fun DrawScope.badges(
        rect: Rect,
        timeline: Timeline,
        index: Int,
    ) {
        val inset = INSET.toPx()
        // What is only on the phone is nobody's favourite yet, so one corner serves both.
        if (timeline.isFavourite(index)) mark(rect.left + inset, rect.bottom - inset, heart, heartShadow)
        if (timeline.isOnlyOnPhone(index)) mark(rect.left + inset, rect.bottom - inset, local, localShadow)
        if (timeline.isLive(index)) mark(rect.right - inset - live.width, rect.bottom - inset, live, liveShadow)
        val duration = timeline.durationMs(index)
        if (duration == null || !timeline.isVideo(index)) return
        val text = text(formatDuration(duration.toLong()), badge)
        val size = plateOf(text)
        plate(Offset(rect.right - inset - size.width, rect.bottom - inset - size.height), text)
    }

    private fun DrawScope.mark(
        left: Float,
        bottom: Float,
        icon: Bitmap,
        shadow: Bitmap,
    ) {
        val canvas = drawContext.canvas.nativeCanvas
        val top = bottom - icon.height
        canvas.drawBitmap(shadow, left, top + 1.dp.toPx(), null)
        canvas.drawBitmap(icon, left, top, null)
    }

    private fun DrawScope.headings(
        stage: Stage,
        timeline: Timeline,
        selection: Selection,
        selecting: Boolean,
    ) {
        val alpha = stage.headingAlpha()
        if (alpha == 0f) return
        val height = maxOf(stage.from.metrics.headingHeight, stage.to.metrics.headingHeight)
        for (index in stage.headings()) {
            val month = timeline.months[index]
            val bottom = stage.headingTop(index) + height - 8.dp.toPx()
            if (bottom <= 0 || bottom - height >= size.height) continue
            val start = stage.viewport.left + HEADING_INSET.toPx()
            val end = size.width - stage.viewport.right - HEADING_INSET.toPx()
            val room = (end - start - CIRCLE.toPx() - 8.dp.toPx()).toInt().coerceAtLeast(0)
            val below = text(labels.detail(month), detail, room)
            // Large letters leave no room for how the month came about, which the title of the page says as well.
            val above =
                text(labels.month(month.month, timeline.placedBy), title, room).takeUnless { it.isLineEllipsized(0) }
                    ?: text(labels.month(month.month), title, room)
            drawText(below, topLeft = Offset(start, bottom - below.size.height), alpha = alpha)
            drawText(
                above,
                topLeft = Offset(start, bottom - below.size.height - above.size.height),
                alpha = alpha,
            )
            if (!selecting) continue
            val all = (month.first until month.first + month.count).all { selection.contains(timeline, it) }
            circle(Offset(end - CIRCLE.toPx(), bottom - CIRCLE.toPx() - 6.dp.toPx()), all, over = false)
        }
    }

    private companion object {
        val CIRCLE = 24.dp
        val INSET = 6.dp
        val BETWEEN = 4.dp
        val HEADING_INSET = 20.dp
    }
}
