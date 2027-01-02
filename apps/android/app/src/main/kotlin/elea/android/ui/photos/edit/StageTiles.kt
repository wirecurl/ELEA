package elea.android.ui.photos.edit

import elea.core.subjects
import elea.engine.Colour
import elea.engine.LookTable
import elea.engine.Pixels
import elea.engine.Stage
import elea.engine.Subject
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** Draws small squares of the states of a photo, and keeps none of them. */
internal class StageTiles(
    /** Pixels along each side of a tile. */
    private val side: Int,
    /** Of a single thread. */
    private val desk: CoroutineDispatcher,
    /** Null when it cannot be had. */
    private val table: suspend (sha256: String) -> ByteArray?,
    private val findSubject: suspend (name: String) -> FoundSubject?,
    /** The photo without its edit, small; null when it cannot be had. */
    private val photo: suspend () -> Pixels?,
) : AutoCloseable {
    private val asking = Mutex()
    private var subject: Subject? = null
    private var isClosed = false

    /** The middle of the photo at this [stage], [side] pixels along each side; null when that cannot be drawn. */
    suspend fun draw(
        stage: Stage,
        side: Int = this.side,
    ): Pixels? {
        if (!stage.isKnown) return null
        val sha256 = LookTable.neededBy(Colour.of(stage.colour).adjustments)
        val bytes = sha256?.let { table(it) ?: return null }
        val found = stage.masks.subjects.map { findSubject(it.map) ?: return null }
        return withContext(desk) {
            asking.withLock {
                if (subject == null && !isClosed) {
                    val pixels = photo()
                    if (pixels != null && !isClosed) subject = Subject(pixels, pixels)
                }
            }
            val about = subject ?: return@withContext null
            for (each in found) about.learn(each.name, each.cells)
            val table = sha256?.let { LookTable.of(it, checkNotNull(bytes)) }
            table.use { about.tile(stage, side, it) }
        }
    }

    /** Whatever is being drawn ends first. */
    override fun close() =
        desk.asExecutor().execute {
            isClosed = true
            subject?.close()
            subject = null
        }
}
