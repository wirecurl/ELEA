package elea.android.ui.places

import android.graphics.Bitmap
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalResources
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.ImageSource
import elea.android.ui.photos.Wanted
import elea.android.ui.photos.decode
import elea.core.ApiException
import elea.store.Library
import elea.store.Tile
import elea.store.TileLook
import kotlinx.coroutines.CoroutineScope
import java.io.File
import java.util.Locale

/** The side of a tile in pixels. */
private const val TILE_PIXELS = 512

/** How the map is drawn for this interface. */
@Composable
internal fun tileLook(): TileLook {
    val german =
        LocalResources.current.configuration.locales[0]
            .language == Locale.GERMAN.language
    return TileLook(MaterialTheme.colorScheme.background.luminance() < 0.5f, german)
}

/** Room for about sixty tiles, which are two screens at least. */
private const val MEMORY = 64L shl 20

/** Why parts of the map are missing. */
internal enum class MapProblem {
    /** The server cannot be reached. */
    OFFLINE,

    /** The server cannot get the map, or answers but not as it should. */
    UNAVAILABLE,
}

/** The tiles of the map in one [look], which all come from the server of the [library]. */
@Stable
internal class Tiles(
    scope: CoroutineScope,
    private val library: Library,
    val look: TileLook,
) : ImageSource<Bitmap> {
    private val loader = ImageLoader(scope, this, MEMORY) { it.allocationByteCount }

    /** Why the last tile that was asked for did not come; null once one does. */
    var problem: MapProblem? by mutableStateOf(null)
        private set

    /** Changes with every tile that arrives. */
    val arrivals: Int get() = loader.arrivals

    operator fun get(tile: Tile): Bitmap? = loader[tile.key]

    fun want(tiles: List<Tile>) {
        val keys = LongArray(tiles.size) { tiles[it].key }
        loader.want(Wanted(keys, IntArray(tiles.size), TILE_PIXELS), fetch = true)
    }

    fun retry() {
        problem = null
        loader.retry()
    }

    override suspend fun find(
        key: Long,
        pixels: Int,
    ): Bitmap? = library.tile(Tile.of(key), look, fetch = false)?.let { read(it) }

    override suspend fun fetch(
        key: Long,
        pixels: Int,
    ): Bitmap? =
        try {
            library.tile(Tile.of(key), look)?.let { read(it) }.also { problem = null }
        } catch (e: ApiException) {
            problem = if (e is ApiException.Unreachable) MapProblem.OFFLINE else MapProblem.UNAVAILABLE
            null
        }

    private suspend fun read(file: File) = decode(file, TILE_PIXELS)
}
