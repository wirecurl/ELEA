package elea.android.widget

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import elea.android.EleaApp
import elea.core.SessionState
import elea.store.Library
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.time.LocalDate
import java.time.ZonedDateTime

/** Keeps the widgets on the home screen up to date, for which nothing runs while there are none. */
internal class Widgets(
    private val app: EleaApp,
) {
    /** Null on a device without a home screen for them. */
    private val manager: AppWidgetManager? = AppWidgetManager.getInstance(app)
    private val drawing = Mutex()

    /** The day the widgets show; null without any. */
    private val shownDay = MutableStateFlow(if (ids().isEmpty()) null else LocalDate.now())

    private var drawn: WidgetContent? = null

    /** Whether a picture could not be had when they were drawn. */
    private var lacksPicture = false

    private fun ids(): IntArray = manager?.getAppWidgetIds(ComponentName(app, MemoryWidget::class.java)) ?: IntArray(0)

    /** Draws them anew whenever what they show has changed, for as long as it runs. */
    suspend fun follow() {
        app.session.state.first { it != SessionState.Starting }
        combine(app.libraries.current, shownDay, ::Pair).collectLatest { (library, day) ->
            if (day == null) return@collectLatest
            // The flows of a library that closes end as if they were cancelled; this goes on with the next one.
            coroutineScope { launch { follow(library, day) } }
        }
    }

    private suspend fun follow(
        library: Library?,
        day: LocalDate,
    ) {
        if (library != null) {
            contents(library, day).collect { draw(it, again = false) }
        } else if (app.session.state.value !is SessionState.SignedIn) {
            draw(WidgetContent.SignedOut, again = false)
        }
    }

    private fun contents(
        library: Library,
        day: LocalDate,
    ): Flow<WidgetContent> =
        combine(library.glimpse(day), library.status.map { it.signedOut }.distinctUntilChanged()) {
            glimpse,
            signedOut,
            ->
            if (signedOut) WidgetContent.SignedOut else contentOf(library, day, glimpse)
        }

    /** Draws them as of now, after asking the server for changes if it is to [sync]. */
    suspend fun update(sync: Boolean = false) {
        val now = ZonedDateTime.now()
        val isShown = ids().isNotEmpty()
        shownDay.value = if (isShown) now.toLocalDate() else null
        MemoryWidget.setAlarm(app, if (isShown) nextDay(now).toInstant() else null)
        if (!isShown) return
        val library = app.library()
        if (library != null && sync) app.catchUp(library)
        if (library != null) {
            draw(contents(library, now.toLocalDate()).first())
        } else if (app.session.state.value !is SessionState.SignedIn) {
            // Otherwise it cannot be opened now, and what they show is still right.
            draw(WidgetContent.SignedOut)
        }
    }

    /** The app came to the front: the server may be there again with a picture that was missing. */
    suspend fun opened() {
        if (lacksPicture) update()
    }

    /** Does nothing if they show the [content], unless [again]: a new one may be there, or another language. */
    private suspend fun draw(
        content: WidgetContent,
        again: Boolean = true,
    ) = drawing.withLock {
        if (manager == null || (content == drawn && !again)) return@withLock
        var isWhole = true
        for (id in ids()) {
            val views = WidgetViews(app, manager.getAppWidgetOptions(id))
            manager.updateAppWidget(id, views.draw(content))
            isWhole = isWhole && !views.lacksPicture
        }
        drawn = content
        lacksPicture = !isWhole
    }
}
