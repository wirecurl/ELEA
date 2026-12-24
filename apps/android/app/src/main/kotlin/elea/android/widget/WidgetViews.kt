package elea.android.widget

import android.animation.ValueAnimator
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.os.Bundle
import android.view.View
import android.view.accessibility.AccessibilityManager
import android.widget.RemoteViews
import androidx.core.graphics.createBitmap
import elea.android.EleaApp
import elea.android.MainActivity
import elea.android.Opening
import elea.android.R
import elea.android.memories.pictureOf
import elea.android.ui.MemoryRoute
import elea.android.ui.photos.Labels
import elea.android.ui.photos.decodeThumbhash
import elea.store.Cover
import elea.store.Highlight
import elea.store.Library
import elea.store.Memory
import elea.store.Scope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import java.time.LocalDate

/** Draws one widget, for the size the [options] say it has. */
internal class WidgetViews(
    private val app: EleaApp,
    options: Bundle,
) {
    private val labels = Labels(app, app.resources)
    private val display = app.resources.displayMetrics

    // Upright a widget is as narrow and as high as it gets.
    private val width = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH).orIfZero(DEFAULT_WIDTH)
    private val height = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT).orIfZero(DEFAULT_HEIGHT)

    /** Whether one of the pictures could not be had. */
    var lacksPicture = false
        private set

    suspend fun draw(content: WidgetContent): RemoteViews {
        val inside =
            when (content) {
                WidgetContent.SignedOut -> message(R.string.widget_signed_out)
                WidgetContent.Empty -> message(R.string.widget_empty)
                is WidgetContent.OfDay -> memories(content.library, content.day, content.memories)
                is WidgetContent.Instead -> highlight(content.library, content.highlight)
            }
        return RemoteViews(app.packageName, R.layout.widget).apply {
            removeAllViews(android.R.id.background)
            addView(android.R.id.background, inside)
        }
    }

    private fun message(text: Int) =
        RemoteViews(app.packageName, R.layout.widget_message).apply {
            setTextViewText(R.id.widget_text, app.getString(text))
            setOnClickPendingIntent(R.id.widget_message, opening(null))
        }

    private suspend fun memories(
        library: Library,
        day: LocalDate,
        memories: List<Memory>,
    ): RemoteViews {
        // What changes by itself gets in the way of a screen reader, and of who wants nothing to move.
        val shown = if (mayTurn()) memories else memories.take(1)
        val pictures =
            coroutineScope {
                shown.map { async { it.cover.firstOrNull()?.let { picture(library, it, shown.size) } } }.awaitAll()
            }
        val views =
            shown.zip(pictures) { memory, picture ->
                val ago = labels.yearsAgo(day.year - memory.year)
                val days = labels.days(memory.firstDay, memory.lastDay)
                val count = labels.count(R.plurals.timeline_count, memory.count)
                picture(
                    picture,
                    ago,
                    days,
                    app.getString(R.string.memory_card, ago, days, count),
                    Opening.Memory(MemoryRoute(day.toString(), memory.year, Scope.ALL.key)),
                )
            }
        return views.singleOrNull() ?: RemoteViews(app.packageName, R.layout.widget_turns).apply {
            removeAllViews(R.id.widget_turns)
            views.forEach { addView(R.id.widget_turns, it) }
        }
    }

    private suspend fun highlight(
        library: Library,
        highlight: Highlight,
    ): RemoteViews {
        val title = app.getString(if (highlight.isFavourite) R.string.widget_favourite else R.string.widget_latest)
        val day = labels.day(highlight.day)
        val picture = picture(library, highlight.cover, count = 1)
        return picture(picture, title, day, "$title, $day", Opening.Photo(highlight.cover.key))
    }

    private fun picture(
        picture: Bitmap?,
        title: String,
        text: String,
        description: String,
        opening: Opening,
    ) = RemoteViews(app.packageName, R.layout.widget_picture).apply {
        setImageViewBitmap(R.id.widget_image, picture)
        setTextViewText(R.id.widget_title, title)
        setTextViewText(R.id.widget_text, text)
        setViewVisibility(R.id.widget_text, if (width < WIDTH_FOR_TEXT) View.GONE else View.VISIBLE)
        setContentDescription(R.id.widget_picture, description)
        setOnClickPendingIntent(R.id.widget_picture, opening(opening))
    }

    private fun opening(opening: Opening?): PendingIntent {
        val intent: Intent = if (opening == null) MainActivity.front(app) else MainActivity.opening(app, opening)
        return PendingIntent.getActivity(
            app,
            0,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
    }

    /** The picture of [cover], or a blur of it while it cannot be had, cut to the shape of the widget. */
    private suspend fun picture(
        library: Library,
        cover: Cover,
        count: Int,
    ): Bitmap? {
        val size =
            pictureSize(
                PictureSize((width * display.density).toInt(), (height * display.density).toInt()),
                PictureSize(display.widthPixels, display.heightPixels),
                count,
            )
        val picture = pictureOf(app, library, cover.key, maxOf(size.width, size.height))
        if (picture == null) lacksPicture = true
        return withContext(Dispatchers.Default) { (picture ?: cover.thumbhash?.let(::blur))?.cutTo(size) }
    }

    private fun mayTurn(): Boolean {
        val accessibility = app.getSystemService(AccessibilityManager::class.java)
        return ValueAnimator.areAnimatorsEnabled() && !accessibility.isTouchExplorationEnabled
    }

    private companion object {
        /** In dp, before the home screen has said how large the widget is. */
        const val DEFAULT_WIDTH = 180
        const val DEFAULT_HEIGHT = 180

        /** In dp; below it there is only room for the title. */
        const val WIDTH_FOR_TEXT = 170

        fun Int.orIfZero(default: Int) = if (this == 0) default else this

        fun blur(thumbhash: ByteArray): Bitmap? =
            decodeThumbhash(thumbhash)?.let {
                Bitmap.createBitmap(it.argb, it.width, it.height, Bitmap.Config.ARGB_8888)
            }

        /** The middle of it, as large as it fits into [size] in the shape of that. */
        fun Bitmap.cutTo(size: PictureSize): Bitmap {
            val scale = maxOf(size.width / width.toFloat(), size.height / height.toFloat())
            val into = createBitmap(size.width, size.height)
            val matrix =
                Matrix().apply {
                    setScale(scale, scale)
                    postTranslate((size.width - width * scale) / 2, (size.height - height * scale) / 2)
                }
            Canvas(into).drawBitmap(this, matrix, Paint(Paint.FILTER_BITMAP_FLAG))
            return into
        }
    }
}
