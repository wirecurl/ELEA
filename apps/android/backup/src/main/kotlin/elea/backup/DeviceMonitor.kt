package elea.backup

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.BatteryManager
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged

/** The state of the phone, at once and on every change. */
internal fun deviceState(context: Context): Flow<DeviceState> =
    callbackFlow {
        val connectivity = context.getSystemService(ConnectivityManager::class.java)
        val battery = context.getSystemService(BatteryManager::class.java)
        val power = context.getSystemService(PowerManager::class.java)

        // From here on changed on the main thread only.
        var network = network(connectivity.getNetworkCapabilities(connectivity.activeNetwork))

        fun look() {
            trySend(DeviceState(network, battery.isCharging, power.isPowerSaveMode))
        }
        look()

        val networks =
            object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(
                    changed: android.net.Network,
                    capabilities: NetworkCapabilities,
                ) {
                    network = network(capabilities)
                    look()
                }

                override fun onLost(lost: android.net.Network) {
                    network = Network.NONE
                    look()
                }
            }
        val receiver =
            object : BroadcastReceiver() {
                override fun onReceive(
                    context: Context,
                    intent: Intent,
                ) = look()
            }
        connectivity.registerDefaultNetworkCallback(networks, Handler(Looper.getMainLooper()))
        // All of these come from the system alone, which reaches a receiver that is not exported as well.
        val changes =
            IntentFilter().apply {
                addAction(BatteryManager.ACTION_CHARGING)
                addAction(BatteryManager.ACTION_DISCHARGING)
                addAction(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED)
            }
        context.registerReceiver(receiver, changes)
        awaitClose {
            connectivity.unregisterNetworkCallback(networks)
            context.unregisterReceiver(receiver)
        }
    }.conflate().distinctUntilChanged()

/** The same split as the jobs' conditions: a job that starts must find its network allowed. */
private fun network(capabilities: NetworkCapabilities?): Network =
    when {
        capabilities == null -> Network.NONE

        !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_ROAMING) -> Network.ROAMING

        capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) &&
            UNMETERED_TRANSPORTS.any(capabilities::hasTransport) -> Network.UNMETERED

        else -> Network.MOBILE
    }

private val UNMETERED_TRANSPORTS =
    listOf(NetworkCapabilities.TRANSPORT_WIFI, NetworkCapabilities.TRANSPORT_ETHERNET)
