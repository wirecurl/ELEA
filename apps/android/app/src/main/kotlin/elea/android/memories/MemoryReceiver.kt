package elea.android.memories

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import elea.android.EleaApp
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import java.time.Instant

/** Hears of the time to tell of the day's memories, and of what makes Android forget it or moves it. */
internal class MemoryReceiver : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        val reminders = (context.applicationContext as EleaApp).reminders
        when (intent.action) {
            RING -> {
                val pending = goAsync()
                MainScope().launch { reminders.ring() }.invokeOnCompletion { pending.finish() }
            }

            Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_TIME_CHANGED, Intent.ACTION_TIMEZONE_CHANGED -> {
                reminders.schedule()
            }
        }
    }

    companion object {
        private const val RING = "elea.android.memories.RING"

        /** Has the app woken at [at], also from Doze but not to the minute, for which Android has a permission; or not. */
        fun setAlarm(
            context: Context,
            at: Instant?,
        ) {
            val alarms = context.getSystemService(AlarmManager::class.java)
            val intent = Intent(context, MemoryReceiver::class.java).setAction(RING)
            val ring = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
            if (at == null) {
                alarms.cancel(ring)
            } else {
                alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at.toEpochMilli(), ring)
            }
        }
    }
}
