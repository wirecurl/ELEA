package elea.android.ui.places

import android.graphics.Bitmap
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.ImageSource
import elea.android.ui.photos.Wanted
import elea.android.ui.photos.decode
import elea.core.ApiException
import elea.store.Library
import elea.store.Tile
import kotlinx.coroutines.CoroutineScope
import java.io.File

/** The side of a tile in pixels. */
internal const val TILE_PIXELS = 256

/** Room for about two hundred tiles, which are a few screens. */
private const val MEMORY = 48L shl 20

/** Why parts of the map are missing. */
internal enum class MapProblem {
    /** The server cannot be reached. */
    OFFLINE,

    /** The server cannot get the map, or answers but not as it should. */
    UNAVAILABLE,
}

/** The tiles of the map, which all come from the server of the [library]. */
@Stable
internal class Tiles(
    scope: CoroutineScope,
    private val library: Library,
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
    ): Bitmap? = library.tile(Tile.of(key), fetch = false)?.let { read(it) }

    override suspend fun fetch(
        key: Long,
        pixels: Int,
    ): Bitmap? =
        try {
            library.tile(Tile.of(key))?.let { read(it) }.also { problem = null }
        } catch (e: ApiException) {
            problem = if (e is ApiException.Unreachable) MapProblem.OFFLINE else MapProblem.UNAVAILABLE
            null
        }

    private suspend fun read(file: File) = decode(file, TILE_PIXELS)
}
