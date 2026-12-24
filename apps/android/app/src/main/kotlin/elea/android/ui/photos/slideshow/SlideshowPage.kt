package elea.android.ui.photos.slideshow

import android.graphics.Bitmap
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.LightSystemIcons
import elea.android.ui.components.SystemBars
import elea.android.ui.components.glassSource
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.WHOLE
import elea.android.ui.photos.decode
import elea.android.ui.photos.previewOf
import elea.android.ui.theme.EleaTheme
import elea.core.ApiException
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.delay
import kotlin.math.abs
import kotlin.time.Duration.Companion.seconds

/** Runs [show] on the whole screen until the user ends it or there is nothing left to show; dark in either theme. */
@Composable
internal fun SlideshowPage(
    show: Slideshow<Bitmap>,
    library: Library,
    labels: Labels,
    onEnd: () -> Unit,
) = EleaTheme(dark = true) {
    LightSystemIcons()
    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
        Slides(show, library, labels, onEnd)
    }
}

@Composable
private fun Slides(
    show: Slideshow<Bitmap>,
    library: Library,
    labels: Labels,
    onEnd: () -> Unit,
) {
    val context = LocalContext.current
    var time by remember { mutableStateOf(context.slideTime) }
    val runs = !show.isPaused && !show.isStuck && !show.isWaiting
    val explores = rememberTouchExploration()
    // Counts what the user does, after which the controls stay for a while.
    var touches by remember { mutableIntStateOf(0) }
    var controls by remember { mutableStateOf(true) }
    var chooses by remember { mutableStateOf(false) }
    val staysPut = show.isPaused || show.isStuck || explores || chooses
    LaunchedEffect(touches, staysPut) {
        controls = true
        if (staysPut) return@LaunchedEffect
        delay(IDLE)
        controls = false
    }

    fun toggle() {
        if (show.isStuck) return
        show.isPaused = !show.isPaused
        touches += 1
    }

    BackHandler(onBack = onEnd)
    if (show.isEmpty) LaunchedEffect(show) { onEnd() }
    for (slide in show.wanted) key(slide.key, show.tries) { Load(show, slide, library) }
    SystemBars(controls)

    val label = show.shown?.let { labels.tile(it.timeline, it.index) }.orEmpty()
    val tapLabel = stringResource(if (show.isPaused) R.string.slideshow_play else R.string.slideshow_pause)
    Box(
        Modifier
            .fillMaxSize()
            .then(if (runs) Modifier.keepScreenOn() else Modifier),
    ) {
        BoxWithConstraints(
            Modifier
                .fillMaxSize()
                .glassSource(depth = 1f)
                .background(MaterialTheme.colorScheme.scrim)
                .semantics {
                    contentDescription = label
                    role = Role.Image
                    onClick(tapLabel) {
                        toggle()
                        true
                    }
                }.swipes { swipe ->
                    when (swipe) {
                        Swipe.NEXT -> show.next()
                        Swipe.PREVIOUS -> show.previous()
                        Swipe.CLOSE -> onEnd()
                    }
                }.pointerInput(show) { detectTapGestures { toggle() } },
            Alignment.Center,
        ) {
            val room = Size(constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat())
            for (slide in listOfNotNull(show.under, show.shown).distinctBy { it.key }) {
                key(slide.key) { SlideLayer(show, slide, room, slide.key == show.shown?.key, runs, time, library) }
            }
        }
        if (show.isStuck) {
            Failed(show::retry, Modifier.align(Alignment.Center))
        } else if (show.isWaiting) {
            Waiting(Modifier.align(Alignment.Center))
        }
        SlideshowControls(
            show,
            controls,
            labels,
            time,
            onTime = {
                time = it
                context.slideTime = it
            },
            onChooses = { chooses = it },
            onToggle = ::toggle,
            onTouch = { touches += 1 },
            onEnd = onEnd,
        )
    }
}

/** How long the controls stay after the user did something. */
private val IDLE = 3.seconds

/** Gets the picture of a [slide] for [show]. */
@Composable
private fun Load(
    show: Slideshow<Bitmap>,
    slide: Slide,
    library: Library,
) {
    val context = LocalContext.current.applicationContext
    LaunchedEffect(show) {
        if (show.picture(slide) != null) return@LaunchedEffect
        val preview =
            try {
                previewOf(library, PhoneImages(context, library.phone), slide.key)
            } catch (_: ApiException) {
                null
            }
        // A smaller one that is there is better than none.
        val picture = preview ?: library.image(slide.key, Rendition.THUMBNAIL, fetch = false)?.let { decode(it, WHOLE) }
        show.arrived(slide.key, picture)
    }
}

private enum class Swipe { NEXT, PREVIOUS, CLOSE }

/** Tells of a finger that moves to one side or down, once it is lifted. */
@Composable
private fun Modifier.swipes(onSwipe: (Swipe) -> Unit): Modifier {
    val latest by rememberUpdatedState(onSwipe)
    return pointerInput(Unit) {
        var way = Offset.Zero
        detectDragGestures(
            onDragStart = { way = Offset.Zero },
            onDragEnd = {
                val far = SWIPE.toPx()
                when {
                    abs(way.x) >= abs(way.y) && abs(way.x) > far -> {
                        latest(
                            if (way.x < 0) Swipe.NEXT else Swipe.PREVIOUS,
                        )
                    }

                    way.y > abs(way.x) && way.y > far -> {
                        latest(Swipe.CLOSE)
                    }
                }
            },
        ) { _, moved -> way += moved }
    }
}

private val SWIPE = 40.dp

/** Whether TalkBack or the like reads what is touched, for which nothing may hide by itself. */
@Composable
private fun rememberTouchExploration(): Boolean {
    val manager = LocalContext.current.getSystemService(AccessibilityManager::class.java)
    var explores by remember { mutableStateOf(manager.isTouchExplorationEnabled) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { explores = it }
        manager.addTouchExplorationStateChangeListener(listener)
        onDispose { manager.removeTouchExplorationStateChangeListener(listener) }
    }
    return explores
}

/** Shows that it takes longer than usual. */
@Composable
private fun Waiting(modifier: Modifier = Modifier) {
    var isLong by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(1.seconds)
        isLong = true
    }
    if (isLong) CircularProgressIndicator(modifier)
}

@Composable
private fun Failed(
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier.padding(24.dp).widthIn(max = 400.dp),
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainer,
    ) {
        Column(Modifier.padding(20.dp), Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.slideshow_failed_title), style = MaterialTheme.typography.titleMedium)
            Text(
                stringResource(R.string.slideshow_failed_text),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
            Button(onRetry, Modifier.align(Alignment.End)) { Text(stringResource(R.string.try_again)) }
        }
    }
}
