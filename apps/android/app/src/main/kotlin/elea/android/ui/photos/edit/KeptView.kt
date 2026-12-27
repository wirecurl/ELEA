package elea.android.ui.photos.edit

import androidx.compose.runtime.saveable.Saver
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json

/**
 * Keeps the [view] of a tool, from which [toTool] makes it again. Not that of another version of the app, which Android
 * keeps through an update.
 */
internal inline fun <T : Any, reified V> viewSaver(
    crossinline view: (T) -> V,
    crossinline toTool: (V) -> T,
): Saver<T, String> =
    Saver(
        save = { Json.encodeToString(view(it)) },
        restore = {
            try {
                toTool(Json.decodeFromString<V>(it))
            } catch (_: SerializationException) {
                null
            }
        },
    )
