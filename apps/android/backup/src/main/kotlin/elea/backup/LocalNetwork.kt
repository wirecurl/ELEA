package elea.backup

import android.Manifest.permission
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import elea.core.isOnLocalNetwork
import okhttp3.HttpUrl

/** From Android 17 on an app reaches servers on the local network only with a permission, asked for on the screen. */
internal class LocalNetwork(
    private val context: Context,
) {
    suspend fun mayReach(server: HttpUrl): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.CINNAMON_BUN ||
            context.checkSelfPermission(permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED ||
            !server.isOnLocalNetwork()
}
