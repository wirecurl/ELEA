package elea.android.ui.photos

import android.content.res.Resources
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import elea.android.R
import elea.store.Library
import elea.store.RefusedChange

/** Where a page shows short messages, and with them when the server refused a change, which was undone. */
@Composable
internal fun Messages(
    library: Library,
    host: SnackbarHostState,
    modifier: Modifier = Modifier,
) {
    val labels = rememberLabels()
    val resources = LocalResources.current
    LaunchedEffect(library, resources) {
        library.refused.collect {
            // It may be the very change the one before says was made.
            host.currentSnackbarData?.dismiss()
            host.showSnackbar(it.text(resources, labels))
        }
    }
    SnackbarHost(host, modifier)
}

private fun RefusedChange.text(
    resources: Resources,
    labels: Labels,
): String {
    leftOut?.let {
        val text = if (code == "asset_trashed") R.plurals.album_left_out_trashed else R.plurals.album_left_out_gone
        return resources.getQuantityString(text, it.count, labels.number(it.count), it.album)
    }
    return resources.getString(
        when (code) {
            null -> R.string.refused_storage
            "asset_trashed" -> R.string.refused_trashed
            "assets_not_found", "asset_not_found" -> R.string.refused_gone
            "album_not_found" -> R.string.refused_album_gone
            "move_forbidden" -> R.string.refused_move
            "shared_library_not_found", "not_a_member" -> R.string.refused_no_shared_library
            else -> R.string.refused_other
        },
    )
}
