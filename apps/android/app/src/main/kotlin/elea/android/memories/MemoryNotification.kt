package elea.android.memories

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.graphics.Bitmap
import android.os.Bundle
import elea.android.EleaApp
import elea.android.MainActivity
import elea.android.Opening
import elea.android.R
import elea.android.ui.MemoryRoute
import elea.android.ui.photos.Labels
import elea.store.Memory
import elea.store.Scope
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import java.time.LocalDate

/** What the notification tells is kept to itself while the app [is locked][isLocked] by its user. */
internal class MemoryNotification(
    private val app: EleaApp,
    private val isLocked: () -> Boolean,
) : MemoryNotice {
    private val manager = app.getSystemService(NotificationManager::class.java)

    /** The key of the photo it shows, also one from before the app was ended. */
    private val shown =
        MutableStateFlow(
            manager.activeNotifications
                .firstOrNull { it.id == NOTIFICATION }
                ?.notification
                ?.extras
                ?.getLong(COVER)
                ?.takeIf { it != 0L },
        )

    /** Withdraws it, for as long as this runs, once the photo it shows is gone from the library or hidden. */
    suspend fun follow() =
        combine(app.libraries.current, shown, ::Pair).collectLatest { (library, key) ->
            if (library == null || key == null) return@collectLatest
            // The flows of a library that closes end as if they were cancelled; this goes on with the next one.
            coroutineScope {
                launch {
                    library.asset(key).first { it == null }
                    withdraw()
                }
            }
        }

    override suspend fun show(
        day: LocalDate,
        memories: List<Memory>,
    ) {
        val library = app.library() ?: return
        val memory = memories.first()
        val cover = if (isLocked()) null else memory.cover.firstOrNull()
        val picture = cover?.let { pictureOf(app, library, it.key, PICTURE_PIXELS) }
        // They may have signed out meanwhile.
        if (app.libraries.current.value !== library) return
        val name = app.getString(R.string.memories)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_DEFAULT),
        )
        val key = cover?.key?.takeIf { picture != null }
        manager.notify(NOTIFICATION, notification(day, memory, others = memories.size - 1, picture, key))
        shown.value = key
    }

    override fun withdraw() {
        manager.cancel(NOTIFICATION)
        shown.value = null
    }

    private fun notification(
        day: LocalDate,
        memory: Memory,
        others: Int,
        picture: Bitmap?,
        cover: Long?,
    ): Notification {
        val open = MainActivity.opening(app, Opening.Memory(MemoryRoute(day.toString(), memory.year, Scope.ALL.key)))
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val builder = if (isLocked()) reticent() else telling(day, memory, others, picture)
        if (cover != null) builder.addExtras(Bundle().apply { putLong(COVER, cover) })
        return builder
            .setContentIntent(PendingIntent.getActivity(app, 0, open, flags))
            .setAutoCancel(true)
            .build()
    }

    private fun telling(
        day: LocalDate,
        memory: Memory,
        others: Int,
        picture: Bitmap?,
    ): Notification.Builder {
        val labels = Labels(app, app.resources)
        val text =
            "${labels.days(memory.firstDay, memory.lastDay)} · ${labels.count(R.plurals.timeline_count, memory.count)}"
        val builder =
            builder()
                .setContentTitle(labels.yearsAgo(day.year - memory.year))
                .setContentText(text)
                // On a locked screen the user decides in the system's settings which of the two shows.
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setPublicVersion(reticent().build())
        if (others > 0) builder.setSubText(labels.count(R.plurals.memory_notification_more, others))
        if (picture != null) {
            builder
                .setLargeIcon(picture)
                .setStyle(
                    Notification
                        .BigPictureStyle()
                        .bigPicture(picture)
                        .bigLargeIcon(null as Bitmap?)
                        .setSummaryText(text),
                )
        }
        return builder
    }

    /** Says that there are memories and nothing of them. */
    private fun reticent() =
        builder()
            .setContentTitle(app.getString(R.string.memories))
            .setContentText(app.getString(R.string.memory_notification_public))

    private fun builder() =
        Notification
            .Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.lucide_rotate_ccw_clock)
            .setCategory(Notification.CATEGORY_RECOMMENDATION)

    companion object {
        private const val CHANNEL = "memories"
        private const val NOTIFICATION = 2
        private const val COVER = "elea.cover"

        /** Wide enough for the large form, which is about as wide as the screen of a phone. */
        private const val PICTURE_PIXELS = 720

        /** Whether Android would show it; the user can also turn off all of the app's notifications or this one kind. */
        fun isAllowed(context: Context): Boolean {
            val manager = context.getSystemService(NotificationManager::class.java)
            return manager.areNotificationsEnabled() &&
                manager.getNotificationChannel(CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE
        }
    }
}
