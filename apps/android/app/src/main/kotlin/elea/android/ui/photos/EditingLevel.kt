package elea.android.ui.photos

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.ui.photos.edit.unlessRefused
import elea.store.Library

/**
 * How much the server of the [library] knows of editing, as [Library.serverEditing] counts it. One that was below the
 * [wanted] level when it was last asked is asked again.
 */
@Composable
internal fun editingLevel(
    library: Library,
    wanted: Int,
): Int {
    val level by library.serverEditing.level.collectAsStateWithLifecycle()
    LaunchedEffect(library, wanted) { if (level < wanted) unlessRefused { library.serverEditing.refresh() } }
    return level
}
