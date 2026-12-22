package elea.android.ui.backup

import android.Manifest.permission
import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.app.ActivityCompat
import androidx.core.net.toUri
import androidx.lifecycle.compose.LifecycleResumeEffect

/** Asked for together: Android shows one dialog for all of them, and the place comes with the photos. */
internal val mediaPermissions: List<String> =
    when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> {
            listOf(
                permission.READ_MEDIA_IMAGES,
                permission.READ_MEDIA_VIDEO,
                permission.READ_MEDIA_VISUAL_USER_SELECTED,
                permission.ACCESS_MEDIA_LOCATION,
            )
        }

        Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> {
            listOf(permission.READ_MEDIA_IMAGES, permission.READ_MEDIA_VIDEO, permission.ACCESS_MEDIA_LOCATION)
        }

        else -> {
            listOf(permission.READ_EXTERNAL_STORAGE, permission.ACCESS_MEDIA_LOCATION)
        }
    }

internal val locationPermissions = listOf(permission.ACCESS_MEDIA_LOCATION)

/** Empty where Android shows notifications without asking. */
internal val notificationPermissions: List<String> =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) listOf(permission.POST_NOTIFICATIONS) else emptyList()

internal fun Context.granted(permissions: List<String>) =
    permissions.all { checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

/**
 * Asks for [permissions]. [answered] learns whether asking again may help: after a second refusal Android answers by
 * itself without a dialog, and only the settings of the app help.
 */
@Composable
internal fun rememberPermissionRequest(
    permissions: List<String>,
    answered: (mayAskAgain: Boolean) -> Unit,
): () -> Unit {
    val activity = LocalActivity.current
    val context = LocalContext.current
    val currentAnswered by rememberUpdatedState(answered)
    var before by rememberSaveable { mutableIntStateOf(0) }
    val launcher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            val explains =
                activity != null &&
                    permissions.any { ActivityCompat.shouldShowRequestPermissionRationale(activity, it) }
            // A grant in part, such as single photos, leaves the dialog for the rest.
            currentAnswered(explains || permissions.count { context.granted(listOf(it)) } > before)
        }
    return {
        before = permissions.count { context.granted(listOf(it)) }
        launcher.launch(permissions.toTypedArray())
    }
}

/** Reads [look] anew whenever the screen comes back, as after a dialog or a visit to the settings. */
@Composable
internal fun <T> rememberOnResume(look: (Context) -> T): T {
    val context = LocalContext.current
    var value by remember { mutableStateOf(look(context)) }
    LifecycleResumeEffect(Unit) {
        value = look(context)
        onPauseOrDispose {}
    }
    return value
}

internal fun Context.runsInBackground(): Boolean =
    getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)

// Without it new photos wait for hours; docs/concept.md has the reasons.
@SuppressLint("BatteryLife")
internal fun Context.askToRunInBackground() {
    val ask = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, "package:$packageName".toUri())
    try {
        startActivity(ask)
    } catch (_: ActivityNotFoundException) {
        // Some phones leave the dialog out but have the list.
        startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
    }
}

internal fun Context.openAppSettings() =
    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:$packageName".toUri()))
