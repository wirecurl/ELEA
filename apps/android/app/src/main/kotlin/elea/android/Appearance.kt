package elea.android

import android.app.UiModeManager
import android.content.Context
import android.os.Build
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** [key] is what is stored. */
enum class ThemeChoice(
    val key: String,
) {
    System("system"),
    Light("light"),
    Dark("dark"),
}

/** The theme the person chose for this device. */
class Appearance(
    private val context: Context,
) {
    private val preferences = context.getSharedPreferences("appearance", Context.MODE_PRIVATE)
    private val _theme = MutableStateFlow(stored())
    val theme: StateFlow<ThemeChoice> = _theme.asStateFlow()

    fun choose(theme: ThemeChoice) {
        preferences.edit { putString(THEME, theme.key) }
        _theme.value = theme
        // The system then starts the app in this theme too. Before Android 12 its start window follows the system's.
        if (Build.VERSION.SDK_INT >= 31) {
            context.getSystemService(UiModeManager::class.java).setApplicationNightMode(
                when (theme) {
                    ThemeChoice.System -> UiModeManager.MODE_NIGHT_AUTO
                    ThemeChoice.Light -> UiModeManager.MODE_NIGHT_NO
                    ThemeChoice.Dark -> UiModeManager.MODE_NIGHT_YES
                },
            )
        }
    }

    private fun stored(): ThemeChoice {
        val key = preferences.getString(THEME, null)
        return ThemeChoice.entries.firstOrNull { it.key == key } ?: ThemeChoice.System
    }

    private companion object {
        const val THEME = "theme"
    }
}
