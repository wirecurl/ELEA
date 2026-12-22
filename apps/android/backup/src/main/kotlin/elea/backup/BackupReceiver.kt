package elea.backup

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Jobs that wait for new media are lost when the phone or an updated app starts anew. */
internal class BackupReceiver : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        val backup = (context.applicationContext as? BackupHost)?.backup ?: return
        val pending = goAsync()
        backup.restarted().invokeOnCompletion { pending.finish() }
    }
}
