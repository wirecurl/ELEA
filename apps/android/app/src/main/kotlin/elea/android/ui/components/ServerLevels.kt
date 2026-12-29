package elea.android.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.core.ApiException
import elea.store.ServerLevel

/** What the server can do, asked again whenever this is first shown. */
@Composable
internal fun currentLevel(of: ServerLevel): Int {
    LaunchedEffect(of) {
        try {
            of.refresh()
        } catch (_: ApiException) {
            // What it said last still holds.
        }
    }
    val level by of.level.collectAsStateWithLifecycle()
    return level
}
