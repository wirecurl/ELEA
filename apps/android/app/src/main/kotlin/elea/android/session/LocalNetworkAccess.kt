package elea.android.session

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import elea.core.isOnLocalNetwork
import kotlinx.coroutines.CompletableDeferred
import okhttp3.HttpUrl

/** From Android 17 on an app reaches servers on the local network only when the person allows it. */
class LocalNetworkAccess internal constructor(
    private val context: Context,
    private val ask: suspend (permission: String) -> Boolean,
) {
    /** Whether the app may connect to [server], after asking the person if it has to. */
    suspend fun ensure(server: HttpUrl): Boolean {
        if (Build.VERSION.SDK_INT < 37) return true
        return !isMissing(server) || ask(Manifest.permission.ACCESS_LOCAL_NETWORK)
    }

    /** Whether the person has to allow the app to connect to [server] first. */
    suspend fun isMissing(server: HttpUrl): Boolean {
        if (Build.VERSION.SDK_INT < 37) return false
        val granted = context.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK)
        return granted != PackageManager.PERMISSION_GRANTED && server.isOnLocalNetwork()
    }
}

@Composable
fun rememberLocalNetworkAccess(): LocalNetworkAccess {
    val context = LocalContext.current
    val answers = remember { mutableListOf<CompletableDeferred<Boolean>>() }
    val launcher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            answers.forEach { it.complete(granted) }
            answers.clear()
        }
    return remember(context, launcher) {
        LocalNetworkAccess(context) { permission ->
            val answer = CompletableDeferred<Boolean>().also(answers::add)
            launcher.launch(permission)
            answer.await()
        }
    }
}
