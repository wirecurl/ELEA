package elea.store

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/** Refused changes nobody was told of yet. The [file] keeps them, as most are refused while the app is not in front. */
internal class Refusals(
    private val file: File,
    private val scope: CoroutineScope,
) {
    private val untold = load().toMutableList()
    private val channel = Channel<RefusedChange>(Channel.UNLIMITED).also { untold.forEach(it::trySend) }

    /** Each goes to one listener, once. */
    val told: Flow<RefusedChange> =
        channel.receiveAsFlow().onEach {
            // Waiting for it could cost the listener the refusal, if they are cancelled then.
            scope.launch(Dispatchers.IO) { keep { remove(it) } }
        }

    fun add(refused: RefusedChange) {
        keep { add(refused) }
        channel.trySend(refused)
    }

    private fun load(): List<RefusedChange> =
        try {
            if (file.exists()) JSON.decodeFromString(file.readText()) else emptyList()
        } catch (_: IOException) {
            emptyList()
        } catch (_: SerializationException) {
            emptyList()
        }

    private fun keep(change: MutableList<RefusedChange>.() -> Unit) =
        synchronized(untold) {
            untold.change()
            try {
                val written = file.resolveSibling("${file.name}.new")
                FileOutputStream(written).use {
                    it.write(JSON.encodeToString<List<RefusedChange>>(untold).encodeToByteArray())
                    it.fd.sync()
                }
                Files.move(written.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE)
            } catch (_: IOException) {
                // On a full phone it is still told while the app lives.
            }
        }

    private companion object {
        val JSON = Json { ignoreUnknownKeys = true }
    }
}
