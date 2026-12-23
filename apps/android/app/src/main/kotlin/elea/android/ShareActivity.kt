package elea.android

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.lifecycle.lifecycleScope
import elea.android.ui.received.ReceiveRoot
import elea.android.ui.received.handedOver
import elea.android.ui.theme.AppTheme
import kotlinx.coroutines.launch

/** Where Android brings photos and videos that another app shares. */
class ShareActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val app = application as EleaApp
        val handed = handedOver(app, intent)
        setContent { AppTheme(app.appearance) { ReceiveRoot(app, handed, onClose = ::finish) } }
    }

    override fun onStart() {
        super.onStart()
        val app = application as EleaApp
        // Someone may have signed this device out while the app was away.
        lifecycleScope.launch { app.session.refresh() }
    }
}
