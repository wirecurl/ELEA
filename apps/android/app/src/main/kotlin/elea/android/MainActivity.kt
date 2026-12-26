package elea.android

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.lifecycle.lifecycleScope
import elea.android.ui.AppRoot
import elea.android.ui.MemoryRoute
import elea.android.ui.components.releaseOrientation
import elea.android.ui.theme.AppTheme
import elea.store.Scope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import java.time.LocalDate
import java.time.format.DateTimeParseException

/** Something of the library to open that was asked for outside the app. */
sealed interface Opening {
    data class Memory(
        val route: MemoryRoute,
    ) : Opening

    data class Photo(
        val key: Long,
    ) : Opening
}

class MainActivity : ComponentActivity() {
    private val openings = Channel<Opening>(Channel.CONFLATED)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // The system keeps what a process asked for that is gone, and who still wants it asks again.
        if (lastNonConfigurationInstance == null) releaseOrientation()
        val app = application as EleaApp
        setContent { AppTheme(app.appearance) { AppRoot(app, openings) } }
        // Coming back out of the recent apps brings the old intent once more.
        val isBack = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (savedInstanceState == null && !isBack) open(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        open(intent)
    }

    private fun open(intent: Intent) {
        intent.opening()?.let { openings.trySend(it) }
    }

    override fun onStart() {
        super.onStart()
        val app = application as EleaApp
        // Someone may have signed this device out while the app was away.
        lifecycleScope.launch { app.session.refresh() }
        app.backup.opened()
        lifecycleScope.launch { app.widgets.opened() }
    }

    companion object {
        private const val DAY = "elea.android.DAY"
        private const val YEAR = "elea.android.YEAR"
        private const val PHOTO = "elea.android.PHOTO"
        private const val LAST_YEAR = 9999

        /** Brings the app to the front as it was left and closes the browser's tab above it. */
        fun front(context: Context): Intent =
            Intent(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)

        /** Opens it in the app; Back leads on into that. */
        fun opening(
            context: Context,
            opening: Opening,
        ): Intent {
            // Extras alone do not tell one pending intent from another.
            val intent = front(context).setIdentifier(opening.toString())
            return when (opening) {
                is Opening.Memory -> intent.putExtra(DAY, opening.route.day).putExtra(YEAR, opening.route.year)
                is Opening.Photo -> intent.putExtra(PHOTO, opening.key)
            }
        }

        /** What an intent asks for, which may come from any app. */
        private fun Intent.opening(): Opening? =
            if (hasExtra(PHOTO)) Opening.Photo(getLongExtra(PHOTO, 0)) else memory()?.let(Opening::Memory)

        private fun Intent.memory(): MemoryRoute? {
            val day =
                try {
                    LocalDate.parse(getStringExtra(DAY) ?: return null)
                } catch (_: DateTimeParseException) {
                    return null
                }
            val year = getIntExtra(YEAR, 0)
            if (day.year > LAST_YEAR || year !in 1 until day.year) return null
            return MemoryRoute(day.toString(), year, Scope.ALL.key)
        }
    }
}
