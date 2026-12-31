package elea.android.ui.photos.edit

import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import elea.android.ui.photos.decoding
import elea.core.ApiException
import elea.store.Asset
import elea.store.Library
import elea.store.RAW_SINCE
import elea.store.SensorLight
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.withContext
import kotlin.time.Duration.Companion.seconds

/** How long to wait before the server is asked again, each time that it could not be. */
private val PAUSES = listOf(2.seconds, 10.seconds, 30.seconds)

/** Gets the light behind a photo, from the server only if it is to `fetch` it. */
internal typealias FindSensorLight = suspend (fetch: Boolean) -> SensorLight?

/**
 * Has the light behind a photo with a RAW while the screen shows the editor of its [state], and lets go of it whenever
 * that is hidden. Until it is there, or where it cannot be had, the [photo] is edited without it.
 */
@Composable
internal fun FollowLight(
    asset: Asset,
    library: Library,
    photo: Source.Ready,
    state: EditorState,
    isHeld: () -> Boolean,
) {
    val editing by library.serverEditing.level.collectAsStateWithLifecycle()
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val activity = LocalActivity.current
    // The photo outlasts a turn of the phone, the state does not.
    SideEffect { state.hasLight = photo.light != null }
    if (!asset.hasRaw || editing < RAW_SINCE) return
    LaunchedEffect(library, asset.key, photo, state, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            lightFrom { fetch -> library.sensorLight(asset.key, fetch) }.hold(
                take = { photo.take(it, state, isHeld) },
                letGo = { if (activity?.isChangingConfigurations != true) photo.show(null, state) },
            )
        }
    }
}

/**
 * The light that [find] has: what the phone has at once, and after that what the server says, which is asked a few times
 * while it cannot be. Nothing for a photo that has none.
 */
internal fun lightFrom(find: FindSensorLight): Flow<SensorLight> =
    flow {
        find(false)?.let { emit(it) }
        for (pause in PAUSES + null) {
            val said =
                try {
                    find(true)
                } catch (_: ApiException) {
                    // The timeline tells it.
                    delay(pause ?: return@flow)
                    continue
                }
            said?.let { emit(it) }
            return@flow
        }
    }

/** Never ends by itself: what was [taken][take] last stays once no more comes, until this is cancelled. */
internal suspend fun <T> Flow<T>.hold(
    take: suspend (T) -> Unit,
    letGo: () -> Unit,
): Nothing =
    try {
        collect(take)
        awaitCancellation()
    } finally {
        letGo()
    }

/**
 * Starts from the light that was [found] as soon as nothing [isHeld], or from the picture where nothing can start from
 * the light.
 */
private suspend fun Source.Ready.take(
    found: SensorLight,
    state: EditorState,
    isHeld: () -> Boolean,
) {
    when (found) {
        is SensorLight.Found -> {
            if (found.rendering == light?.rendering) return
            val picture = withContext(decoding) { SensorPicture.of(found) } ?: return
            onceLetGo(isHeld) {
                show(picture, state)
                state.startFromLight()
            }
        }

        SensorLight.Refused -> {
            onceLetGo(isHeld) {
                show(null, state)
                state.leaveLight()
            }
        }
    }
}

/** At once for the photo and its [state], as what is shown is what is saved. */
private fun Source.Ready.show(
    light: SensorPicture?,
    state: EditorState,
) {
    this.light = light
    state.hasLight = light != null
}

/** Has the [state] know whether a finger is on what this is laid on, whatever that does with it. */
internal fun Modifier.telling(state: EditorState): Modifier =
    pointerInput(state) {
        try {
            awaitPointerEventScope {
                while (true) state.isTouched = awaitPointerEvent(PointerEventPass.Initial).changes.any { it.pressed }
            }
        } finally {
            state.isTouched = false
        }
    }
