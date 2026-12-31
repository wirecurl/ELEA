package elea.store

import okio.Buffer
import okio.BufferedSource
import okio.buffer
import okio.sink
import java.io.File
import java.io.IOException
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlin.coroutines.cancellation.CancellationException

/** What there is of an asset to look at. */
public enum class Rendition(
    internal val path: String,
    /** The pixels it fits; null for one of any size. */
    internal val side: Int? = null,
) {
    /** A JPEG that fits 512 pixels. */
    THUMBNAIL("thumbnail", 512),

    /** A JPEG that fits 2048 pixels. */
    PREVIEW("preview", 2048),

    /** The file the asset shows, as it arrived. The phone may not be able to decode it. */
    ORIGINAL("original"),
}

/**
 * Files from the server, kept in [root] up to [limit] bytes. The least recently used go first; a file's time of
 * modification tells when it was last used. Android may delete them, too.
 */
internal class MediaCache(
    private val root: File,
    private val limit: Long = LIMIT,
    private val now: () -> Long = System::currentTimeMillis,
) {
    /** What files are called until they are whole, unlike those an earlier process left. */
    private val partials = "$PARTIAL-${UUID.randomUUID()}-"

    /** What the files take, known once one was written. */
    private var used: Long? = null
    private var closed = false

    /** The file of a rendition in one version, if it is there. [id] is the asset's, for an original the file's own. */
    fun find(
        rendition: Rendition,
        id: String,
        version: Int,
    ): File? = touched(file(rendition, id, version))

    private fun touched(file: File): File? {
        val modified = file.lastModified()
        if (modified == 0L) return null
        // Not on every use, to keep them cheap.
        if (now() - modified > TOUCH_AFTER) file.setLastModified(now())
        return file
    }

    fun write(
        rendition: Rendition,
        id: String,
        version: Int,
        content: BufferedSource,
    ): File = write(file(rendition, id, version), content)

    /** The picture of the face with this [id] in one version, if it is there. */
    fun findFace(
        id: String,
        version: Int,
    ): File? = touched(file(FACES, id, version))

    fun writeFace(
        id: String,
        version: Int,
        content: BufferedSource,
    ): File = write(file(FACES, id, version), content)

    /** What the server made of the file with this [id] in full size in one version, if it is there. */
    fun findFull(
        id: String,
        version: Int,
    ): File? = touched(file(FULL, id, version))

    fun writeFull(
        id: String,
        version: Int,
        content: BufferedSource,
    ): File = write(file(FULL, id, version), content)

    /**
     * The preview of the file with this [id] in one version in the colours that edits are drawn from, if it is there. It is
     * empty when the other preview has all of them.
     */
    fun findWide(
        id: String,
        version: Int,
    ): File? = touched(file(WIDE, id, version))

    fun writeWide(
        id: String,
        version: Int,
        content: BufferedSource,
    ): File = write(file(WIDE, id, version), content)

    /**
     * The light behind the file with this [id] in one version, if all of it is there: its picture, and how the camera's
     * comes from it.
     */
    fun findLight(
        id: String,
        version: Int,
    ): SensorLight.Found? {
        val rendering = touched(file(RENDERING, id, version)) ?: return null
        val picture = touched(file(LIGHT, id, version)) ?: return null
        return SensorLight.Found(picture, rendering.readText())
    }

    /** Keeps the [picture] of the light, which counts once [writeRendering] has said how the camera's comes from it. */
    fun writeLight(
        id: String,
        version: Int,
        picture: BufferedSource,
    ): File {
        file(RENDERING, id, version).delete()
        return write(file(LIGHT, id, version), picture)
    }

    fun writeRendering(
        id: String,
        version: Int,
        rendering: String,
    ): File = write(file(RENDERING, id, version), Buffer().writeUtf8(rendering))

    fun dropLight(
        id: String,
        version: Int,
    ) {
        file(RENDERING, id, version).delete()
        file(LIGHT, id, version).delete()
    }

    /** Deletes the pictures [of] all but what [stays], and what an earlier process began to write. */
    fun keep(
        of: Pictured,
        stays: (String) -> Boolean,
    ) = when (of) {
        Pictured.FACES -> {
            keep(FACES, stays)
        }

        Pictured.OWN -> {
            (Rendition.entries.map { it.path } + FULL + WIDE + LIGHT + RENDERING).forEach {
                keep(it, stays)
            }
        }

        Pictured.SHARED -> {
            keep(SHARED, stays)
        }
    }

    /** A rendition of the asset with this [id], which the user sees through an album alone, if it is there. */
    fun findShared(
        rendition: Rendition,
        id: String,
        version: Int,
    ): File? = touched(file("$SHARED/${rendition.path}", id, version))

    fun writeShared(
        rendition: Rendition,
        id: String,
        version: Int,
        content: BufferedSource,
    ): File = write(file("$SHARED/${rendition.path}", id, version), content)

    private fun keep(
        directory: String,
        stays: (String) -> Boolean,
    ) = root
        .resolve(directory)
        .walk()
        .filter { it.isFile }
        .toList()
        .filterNot { it.name.startsWith(partials) || (!it.isPartial && stays(it.name.substringBefore('.'))) }
        .forEach { if (!it.delete() && it.exists()) throw IOException("cannot delete $it") }

    /** The file of a map tile, however old it is. Reading it does not count as a use: its time says when it came. */
    fun find(
        tile: Tile,
        look: TileLook,
    ): File? = file(tile, look).takeIf(File::exists)

    /** Whether a [tile] that is there came so long ago that the server may have a newer one. */
    fun isOld(
        tile: Tile,
        look: TileLook,
    ): Boolean = now() - file(tile, look).lastModified() > TILE_KEEPS

    fun write(
        tile: Tile,
        look: TileLook,
        content: BufferedSource,
    ): File = write(file(tile, look), content)

    private fun write(
        file: File,
        content: BufferedSource,
    ): File {
        val directory = checkNotNull(file.parentFile)
        directory.mkdirs()
        // Under a name of its own until it is whole, so nobody reads half a file and two writes do not mix.
        val partial = File.createTempFile(partials, null, directory)
        try {
            partial.sink().buffer().use { it.writeAll(content) }
            partial.setLastModified(now())
            keep(partial, file)
        } finally {
            partial.delete()
        }
        grow(file.length())
        return file
    }

    /** Nothing is written after this, so that what is deleted then stays deleted. */
    @Synchronized
    fun close() {
        closed = true
    }

    @Synchronized
    private fun keep(
        partial: File,
        file: File,
    ) {
        if (closed) throw CancellationException("the library is closed")
        if (!partial.renameTo(file)) throw IOException("cannot write $file")
    }

    @Synchronized
    private fun grow(size: Long) {
        val total = used?.plus(size) ?: files().sumOf { it.length() }
        used = if (total > limit) evict() else total
    }

    /** Makes some room, so that not every write has to; says what is left. */
    private fun evict(): Long {
        val files = files().map { it to it.lastModified() }.sortedBy { it.second }
        var left = files.sumOf { it.first.length() }
        for ((file, modified) in files) {
            if (left <= limit / 10 * 9) break
            // Another write is still filling it, unless that was given up long ago.
            if (file.isPartial && now() - modified < TOUCH_AFTER) continue
            val size = file.length()
            if (file.delete()) left -= size
        }
        return left
    }

    private val File.isPartial get() = name.startsWith(PARTIAL)

    private fun files() = root.walk().filter { it.isFile }.toList()

    /** The id comes from the server and names a file, so it must be one. Its end differs most between assets. */
    private fun file(
        rendition: Rendition,
        id: String,
        version: Int,
    ): File = file(rendition.path, id, version)

    private fun file(
        directory: String,
        id: String,
        version: Int,
    ): File {
        val name = UUID.fromString(id).toString()
        return root.resolve(directory).resolve(name.takeLast(2)).resolve("$name.${version.toHexString()}")
    }

    private fun file(
        tile: Tile,
        look: TileLook,
    ) = root.resolve("tiles").resolve(look.directory).resolve(tile.path)

    private companion object {
        /** As long as the server lets a tile be kept. */
        val TILE_KEEPS = TimeUnit.DAYS.toMillis(1)

        const val FACES = "faces"
        const val SHARED = "shared"
        const val FULL = "full"
        const val WIDE = "wide"
        const val LIGHT = "light"
        const val RENDERING = "rendering"
        const val PARTIAL = "partial"
        const val LIMIT = 1L shl 30
        val TOUCH_AFTER = TimeUnit.DAYS.toMillis(1)
    }
}
