package elea.android.session

import android.app.ForegroundServiceStartNotAllowedException
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import elea.android.EleaApp
import elea.android.MainActivity
import elea.android.R
import elea.core.BrowserSignInState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Keeps the process running while the browser is in front, so that it can take the answer: without it Android freezes
 * the app within seconds once the person looks into a third one, such as a password manager. The system allows a short
 * service three minutes; after that the app is an ordinary one in the background, which mostly still works.
 */
class SignInService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    override fun onStartCommand(
        intent: Intent?,
        flags: Int,
        startId: Int,
    ): Int {
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
        } else {
            startForeground(NOTIFICATION, notification())
        }
        scope.launch {
            (application as EleaApp).browserSignIn.state.first {
                it is BrowserSignInState.Idle || it is BrowserSignInState.Failed
            }
            stopSelf(startId)
        }
        return START_NOT_STICKY
    }

    override fun onTimeout(startId: Int) = stopSelf()

    override fun onDestroy() = scope.cancel()

    override fun onBind(intent: Intent?): IBinder? = null

    private fun notification(): Notification {
        val channel =
            NotificationChannel(CHANNEL, getString(R.string.sign_in_channel), NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val open = PendingIntent.getActivity(this, 0, MainActivity.front(this), PendingIntent.FLAG_IMMUTABLE)
        return Notification
            .Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.lucide_globe)
            .setContentTitle(getString(R.string.sign_in_waiting_title))
            .setContentIntent(open)
            .setOngoing(true)
            .build()
    }

    companion object {
        private const val CHANNEL = "sign-in"
        private const val NOTIFICATION = 1

        /** To be called while the app is in front. */
        fun start(context: Context) {
            try {
                context.startForegroundService(Intent(context, SignInService::class.java))
            } catch (e: IllegalStateException) {
                // The app has just left the front; the sign-in goes on without the service.
                if (Build.VERSION.SDK_INT >= 31 && e !is ForegroundServiceStartNotAllowedException) throw e
            }
        }
    }
}
