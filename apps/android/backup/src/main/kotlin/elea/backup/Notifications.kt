package elea.backup

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context

internal class Notifications(
    private val context: Context,
) {
    private val manager = context.getSystemService(NotificationManager::class.java)

    /** A long transfer, which Android runs only with a notification. */
    fun transfer(progress: Progress): Notification {
        channel(PROGRESS_CHANNEL, R.string.backup_channel_progress, NotificationManager.IMPORTANCE_LOW)
        val all = progress.done + progress.left
        return builder(PROGRESS_CHANNEL)
            .setContentTitle(context.getString(R.string.backup_progress_title))
            .setContentText(
                if (all == 0) null else context.getString(R.string.backup_progress_text, progress.done, all),
            ).setProgress(all, progress.done, all == 0)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_PROGRESS)
            .build()
    }

    /** Without the permission for notifications Android drops it silently; the app shows the same. */
    fun show(waiting: Waiting?) {
        val text =
            when (waiting) {
                Waiting.SIGNED_OUT -> R.string.backup_stopped_signed_out
                Waiting.MEDIA_ACCESS -> R.string.backup_stopped_media
                Waiting.LOCATION_ACCESS -> R.string.backup_stopped_location
                Waiting.LOCAL_NETWORK -> R.string.backup_stopped_local_network
                else -> return manager.cancel(STOPPED)
            }
        channel(STOPPED_CHANNEL, R.string.backup_channel_stopped, NotificationManager.IMPORTANCE_DEFAULT)
        val notification =
            builder(STOPPED_CHANNEL)
                .setContentTitle(context.getString(R.string.backup_stopped_title))
                .setContentText(context.getString(text))
                .setStyle(Notification.BigTextStyle().bigText(context.getString(text)))
                .setAutoCancel(true)
                .build()
        manager.notify(STOPPED, notification)
    }

    private fun builder(channel: String) =
        Notification
            .Builder(context, channel)
            .setSmallIcon(R.drawable.backup_notification)
            .setContentIntent(
                context.packageManager.getLaunchIntentForPackage(context.packageName)?.let {
                    PendingIntent.getActivity(context, 0, it, PendingIntent.FLAG_IMMUTABLE)
                },
            )

    private fun channel(
        id: String,
        name: Int,
        importance: Int,
    ) = manager.createNotificationChannel(NotificationChannel(id, context.getString(name), importance))

    companion object {
        const val TRANSFER = 4_711_009
        private const val STOPPED = 4_711_010
        private const val PROGRESS_CHANNEL = "backup_progress"
        private const val STOPPED_CHANNEL = "backup_stopped"
    }
}
