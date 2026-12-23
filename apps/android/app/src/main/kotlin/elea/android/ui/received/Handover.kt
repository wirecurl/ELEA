package elea.android.ui.received

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.core.content.IntentCompat
import elea.android.ui.backup.granted
import elea.android.ui.backup.locationPermissions
import elea.media.openUnconverted
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream

/** A file of another app. Both ask that app, which may take its time, fail or say what is not true. */
internal class Handout(
    val name: () -> String?,
    /** Fails with an [IOException] only. */
    val open: () -> InputStream,
)

/** What another app shares. */
internal class Handover(
    val files: List<Handout>,
    /** Whether Android's own media store gives some of it, which holds back places. */
    val fromMediaStore: Boolean,
)

internal fun handedOver(
    context: Context,
    intent: Intent,
): Handover {
    val uris = streams(intent)
    return Handover(
        uris.map { uri -> Handout({ context.contentResolver.nameOf(uri) }) { context.read(uri) } },
        fromMediaStore = uris.any(::isInMediaStore),
    )
}

private fun streams(intent: Intent): List<Uri> =
    try {
        val streams =
            if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
                IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
            } else {
                listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
            }
        val clip = intent.clipData
        streams
            .ifEmpty { List(clip?.itemCount ?: 0) { clip?.getItemAt(it)?.uri } }
            .filterNotNull()
            .distinct()
    } catch (_: RuntimeException) {
        // Any app can put anything into an intent, also what cannot be unpacked.
        emptyList()
    }

private fun Context.read(uri: Uri): InputStream {
    // A path, or a file of this app itself, would let another app upload what is none of its business.
    if (uri.scheme != ContentResolver.SCHEME_CONTENT || isOwn(uri)) throw IOException("not a file of another app")
    return try {
        contentResolver.read(uri, withPlace = isInMediaStore(uri) && granted(locationPermissions))
    } catch (e: RuntimeException) {
        // What fails in the other app arrives here as it was thrown there.
        throw IOException("the other app does not give the file", e)
    }
}

private fun ContentResolver.read(
    uri: Uri,
    withPlace: Boolean,
): InputStream {
    if (withPlace) {
        try {
            return openUnconverted(MediaStore.setRequireOriginal(uri)).createInputStream()
        } catch (_: RuntimeException) {
            // Android gives some of its media only without the place.
        } catch (_: FileNotFoundException) {
            // As above.
        }
    }
    if (isInMediaStore(uri)) return openUnconverted(uri).createInputStream()
    return openInputStream(uri) ?: throw FileNotFoundException()
}

private fun Context.isOwn(uri: Uri): Boolean =
    packageManager.resolveContentProvider(providerOf(uri.authority), 0)?.packageName == packageName

private fun isInMediaStore(uri: Uri) = providerOf(uri.authority) == MediaStore.AUTHORITY

/** The provider Android asks for an [authority], which may name a user of the phone before it, such as `0@media`. */
internal fun providerOf(authority: String?): String = authority.orEmpty().substringAfterLast('@')

private fun ContentResolver.nameOf(uri: Uri): String? =
    try {
        query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
    } catch (_: RuntimeException) {
        // Without a name it is as good.
        null
    }
