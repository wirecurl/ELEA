package elea.android

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.lifecycle.lifecycleScope
import elea.android.ui.AppRoot
import elea.android.ui.theme.AppTheme
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val app = application as EleaApp
        setContent { AppTheme(app.appearance) { AppRoot(app) } }
    }

    override fun onStart() {
        super.onStart()
        val app = application as EleaApp
        // Someone may have signed this device out while the app was away.
        lifecycleScope.launch { app.session.refresh() }
        app.backup.opened()
    }

    companion object {
        /** Brings the app to the front as it was left and closes the browser's tab above it. */
        fun front(context: Context): Intent =
            Intent(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    }
}
