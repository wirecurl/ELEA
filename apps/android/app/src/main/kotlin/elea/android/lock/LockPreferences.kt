package elea.android.lock

import android.content.Context
import androidx.core.content.edit

internal class LockPreferences(
    context: Context,
) : LockStore {
    private val preferences = context.getSharedPreferences("lock", Context.MODE_PRIVATE)

    override var choice: LockChoice
        get() {
            val default = LockChoice()
            val delay = preferences.getString(DELAY, null)
            return LockChoice(
                isOn = preferences.getBoolean(ON, default.isOn),
                delay = LockDelay.entries.firstOrNull { it.key == delay } ?: default.delay,
            )
        }
        set(value) =
            preferences.edit {
                putBoolean(ON, value.isOn)
                putString(DELAY, value.delay.key)
            }

    private companion object {
        const val ON = "on"
        const val DELAY = "delay"
    }
}
