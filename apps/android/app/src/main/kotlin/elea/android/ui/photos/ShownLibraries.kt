package elea.android.ui.photos

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import elea.store.Library
import elea.store.Scope

/** Which libraries the pages show: one choice for all of them, which a new start of the app forgets. */
@Stable
internal class ShownLibraries(
    scope: Scope = Scope.ALL,
) {
    var scope: Scope by mutableStateOf(scope)

    /** Whether there is a shared library, and with it something to choose. */
    var hasChoice: Boolean by mutableStateOf(false)
        private set

    val leavesOut: Boolean get() = scope != Scope.ALL

    /** Without a shared library what was chosen would hide photos for good. */
    fun knows(hasShared: Boolean) {
        hasChoice = hasShared
        if (!hasShared) scope = Scope.ALL
    }

    companion object {
        val Saver: Saver<ShownLibraries, String> =
            Saver({ it.scope.key }, { key -> ShownLibraries(Scope.entries.first { it.key == key }) })
    }
}

@Composable
internal fun rememberShownLibraries(library: Library): ShownLibraries {
    val shown = rememberSaveable(library.userId, saver = ShownLibraries.Saver) { ShownLibraries() }
    LaunchedEffect(library, shown) { library.hasSharedLibrary.collect(shown::knows) }
    return shown
}

/** The filter on pages that only follow the choice: there just while a library is left out. */
@Composable
internal fun LeftOutFilter(shown: ShownLibraries) {
    if (shown.leavesOut) LibraryFilter(shown.scope) { shown.scope = it }
}
