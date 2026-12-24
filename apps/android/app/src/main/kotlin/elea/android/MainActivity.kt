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
import elea.android.ui.theme.AppTheme
import elea.store.Scope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import java.time.LocalDate
import java.time.format.DateTimeParseException

class MainActivity : ComponentActivity() {
    /** Pages to open that were asked for outside the app. */
    private val openings = Channel<MemoryRoute>(Channel.CONFLATED)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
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
        intent.memory()?.let { openings.trySend(it) }
    }

    override fun onStart() {
        super.onStart()
        val app = application as EleaApp
        // Someone may have signed this device out while the app was away.
        lifecycleScope.launch { app.session.refresh() }
        app.backup.opened()
    }

    companion object {
        private const val DAY = "elea.android.DAY"
        private const val YEAR = "elea.android.YEAR"
        private const val LAST_YEAR = 9999

        /** Brings the app to the front as it was left and closes the browser's tab above it. */
        fun front(context: Context): Intent =
            Intent(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)

        /** Opens a [memory] in the app; Back leads on into that. */
        fun opening(
            context: Context,
            memory: MemoryRoute,
        ): Intent =
            front(context)
                // Extras alone do not tell one pending intent from another.
                .setIdentifier("memory ${memory.day} ${memory.year}")
                .putExtra(DAY, memory.day)
                .putExtra(YEAR, memory.year)

        /** The memory an intent asks for, which may come from any app. */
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
