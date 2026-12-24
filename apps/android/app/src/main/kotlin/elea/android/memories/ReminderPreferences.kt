package elea.android.memories

import android.content.Context
import androidx.core.content.edit
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime

internal class ReminderPreferences(
    context: Context,
) : ReminderStore {
    private val preferences = context.getSharedPreferences("memories", Context.MODE_PRIVATE)

    override var user: String?
        get() = preferences.getString(USER, null)
        set(value) = preferences.edit { putString(USER, value) }

    override var reminder: Reminder
        get() {
            val default = Reminder()
            return Reminder(
                isOn = preferences.getBoolean(ON, default.isOn),
                time = LocalTime.ofSecondOfDay(preferences.getInt(TIME, default.time.toSecondOfDay()).toLong()),
                chosenAt = Instant.ofEpochMilli(preferences.getLong(CHOSEN_AT, default.chosenAt.toEpochMilli())),
                done =
                    preferences
                        .getString(DONE, null)
                        .orEmpty()
                        .split(' ')
                        .mapNotNull { it.toLongOrNull()?.let(LocalDate::ofEpochDay) },
                isAnswered = preferences.getBoolean(ANSWERED, default.isAnswered),
            )
        }
        set(value) =
            preferences.edit {
                putBoolean(ON, value.isOn)
                putInt(TIME, value.time.toSecondOfDay())
                putLong(CHOSEN_AT, value.chosenAt.toEpochMilli())
                putString(DONE, value.done.joinToString(" ") { it.toEpochDay().toString() })
                putBoolean(ANSWERED, value.isAnswered)
            }

    private companion object {
        const val USER = "user"
        const val ON = "on"
        const val TIME = "time"
        const val CHOSEN_AT = "chosen_at"
        const val DONE = "done"
        const val ANSWERED = "answered"
    }
}
