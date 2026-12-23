package elea.android.ui.photos

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.core.content.edit
import elea.android.R
import elea.android.ui.backup.AllowButton
import elea.android.ui.backup.AttentionCard
import elea.android.ui.backup.mediaPermissions
import elea.android.ui.backup.openAppSettings
import elea.android.ui.backup.rememberOnResume
import elea.android.ui.backup.rememberPermissionRequest
import elea.android.ui.components.GroupRow
import elea.media.MediaAccess
import elea.media.MediaStoreIndex

/** What of the phone's photos the app may see now. */
@Composable
private fun rememberMediaAccess(): MediaAccess = rememberOnResume { MediaStoreIndex(it).access() }

/** Offers once to show the photos of the phone, until the user takes it up or declines. The settings have it for later. */
@Composable
internal fun PhoneOffer() {
    val context = LocalContext.current
    val answers = remember(context) { context.offers() }
    var declined by rememberSaveable { mutableStateOf(answers.getBoolean(DECLINED, false)) }

    fun decline() {
        declined = true
        answers.edit { putBoolean(DECLINED, true) }
    }
    val access = rememberMediaAccess()
    val ask = rememberPermissionRequest(mediaPermissions) { if (!MediaStoreIndex(context).access().any) decline() }
    if (declined || access.any) return
    AttentionCard(
        R.drawable.lucide_smartphone,
        stringResource(R.string.phone_offer_title),
        listOfNotNull(
            stringResource(R.string.phone_offer_text),
            // Only from Android 14 on is there a choice.
            stringResource(R.string.phone_offer_all).takeIf { Build.VERSION.SDK_INT >= 34 },
        ).joinToString(" "),
    ) {
        TextButton(::decline) { Text(stringResource(R.string.backup_not_now)) }
        AllowButton(R.string.backup_allow, ask)
    }
}

private fun Context.offers(): SharedPreferences = getSharedPreferences("offers", Context.MODE_PRIVATE)

private const val DECLINED = "phone_declined"

/** The row of the settings that says which photos of the phone show, and leads to where that is changed. */
@Composable
internal fun PhonePhotosRow() {
    val context = LocalContext.current
    val access = rememberMediaAccess()
    val ask =
        rememberPermissionRequest(mediaPermissions) { mayAskAgain ->
            if (!mayAskAgain && !MediaStoreIndex(context).access().all) context.openAppSettings()
        }
    GroupRow(
        stringResource(R.string.phone_photos),
        icon = R.drawable.lucide_images,
        summary =
            stringResource(
                when {
                    access.all -> R.string.phone_photos_all
                    access.any -> R.string.phone_photos_selected
                    else -> R.string.phone_photos_none
                },
            ),
    ) { if (access.all) context.openAppSettings() else ask() }
}
