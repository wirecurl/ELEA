package elea.android.ui.albums

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.ui.platform.LocalContext
import elea.android.ui.photos.thumbnails
import elea.store.Album
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn

/** The user's albums with their covers: what outlasts a rotation, and the way to a page above them and back. */
@Stable
class Albums internal constructor(
    context: Context,
    internal val library: Library,
) : RetainObserver {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    internal val covers = thumbnails(context, library, scope, most = 64L shl 20)

    /** Null until they are read, which begins when something shows them. */
    internal val all: StateFlow<List<Album>?> =
        library.albums().stateIn(scope, SharingStarted.WhileSubscribed(stopTimeoutMillis = 5_000), null)

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = scope.cancel()

    override fun onUnused() = scope.cancel()
}

@Composable
fun rememberAlbums(library: Library): Albums {
    val context = LocalContext.current.applicationContext
    return retain(library) { Albums(context, library) }
}
