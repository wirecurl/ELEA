package elea.android.widget

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.os.Bundle
import elea.android.EleaApp
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import java.time.Instant
import kotlin.time.Duration.Companion.minutes

/** Hears what the home screen wants of the widget, and of what changes the day or the language it is in. */
internal class MemoryWidget : AppWidgetProvider() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        when (intent.action) {
            NEXT_DAY, Intent.ACTION_TIME_CHANGED, Intent.ACTION_TIMEZONE_CHANGED -> update(context, sync = true)
            Intent.ACTION_LOCALE_CHANGED -> update(context)
            else -> super.onReceive(context, intent)
        }
    }

    /** Comes after a restart of the phone and an update of the app as well. */
    override fun onUpdate(
        context: Context,
        manager: AppWidgetManager,
        ids: IntArray,
    ) = update(context)

    override fun onAppWidgetOptionsChanged(
        context: Context,
        manager: AppWidgetManager,
        id: Int,
        options: Bundle,
    ) = update(context)

    override fun onDisabled(context: Context) = update(context)

    /** Android may end the process as soon as a receiver is done. */
    private fun update(
        context: Context,
        sync: Boolean = false,
    ) {
        val widgets = (context.applicationContext as EleaApp).widgets
        val pending = goAsync()
        MainScope().launch { widgets.update(sync) }.invokeOnCompletion { pending.finish() }
    }

    companion object {
        private const val NEXT_DAY = "elea.android.widget.NEXT_DAY"

        /** The least that Android allows without a permission for exact alarms. */
        private val LATEST = 10.minutes

        /** Has the widget updated once the phone is awake after [at], for which nothing wakes it; or no longer. */
        fun setAlarm(
            context: Context,
            at: Instant?,
        ) {
            val alarms = context.getSystemService(AlarmManager::class.java)
            val intent = Intent(context, MemoryWidget::class.java).setAction(NEXT_DAY)
            val next = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
            if (at == null) {
                alarms.cancel(next)
            } else {
                alarms.setWindow(AlarmManager.RTC, at.toEpochMilli(), LATEST.inWholeMilliseconds, next)
            }
        }
    }
}
