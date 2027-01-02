package elea.android.ui.photos.edit

import android.graphics.Bitmap
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.ui.photos.Labels
import elea.android.ui.photos.decoding
import elea.core.Full
import elea.core.Mask
import elea.engine.Improved
import elea.engine.Improvement
import elea.engine.LaidImprovement
import elea.engine.Pixels
import elea.engine.Stage
import elea.engine.Start
import elea.engine.Unsuited
import elea.engine.improvements
import elea.engine.startsOf
import elea.engine.withImprovement
import elea.store.Library
import kotlinx.coroutines.withContext
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** So many pixels of a photo tell what suits it. */
private const val READ_PIXELS = 40_000

/** How strong one is where nothing tells how strong it would begin. */
private const val MIDDLE = 60

/** What is to look better. */
internal enum class Part(
    @StringRes val label: Int,
    @DrawableRes val icon: Int,
) {
    PHOTO(R.string.edit_improve_photo, R.drawable.lucide_image),
    SKY(R.string.edit_improve_sky, R.drawable.lucide_cloud),
}

/** Makes more of a part of the photo at a touch, by masks that the user can go on with. */
@Stable
internal class Improvements(
    private val state: EditorState,
    private val sky: SkySearch,
    open: MutableState<Part>,
    /** The middle of the photo at a stage; null when that cannot be drawn. */
    private val draw: suspend (Stage) -> Pixels?,
) {
    /** One of those to choose from, or none for null. */
    data class Offer(
        val improvement: Improvement?,
        /** What the photo is with it; null while nothing tells where the sky is. */
        val step: Step?,
        /** What is in the way of it. */
        val full: Full? = null,
    )

    /** The part that the user chose. */
    private var wanted by open

    /** Those there is something to say of. */
    val parts: List<Part> get() = if (sky.sought == null) emptyList() else Part.entries

    val part: Part get() = wanted.takeIf { it in parts } ?: Part.PHOTO

    val sought: Sought get() = sky.sought ?: Sought.Searching

    private val starts: List<Start>? get() = (sought as? Sought.Found)?.starts

    /** What the photo has, also while a finger changes how strong. */
    val laid: LaidImprovement? by derivedStateOf { laidIn(state.now) }

    /** Empty where nothing suits the photo. */
    val offers: List<Offer> by derivedStateOf(::offered)

    /** Why some of them are not offered. */
    val unsuited: List<Unsuited> get() = starts.orEmpty().mapNotNull { it.unsuited }.distinct()

    /** What was taken away last, for those who do not see it. */
    var gone: Improvement? by mutableStateOf(null)
        private set

    /** Shows what there is for a [part]. Chosen once more, it may be meant to try again. */
    fun open(part: Part) {
        wanted = part
        if (part == Part.SKY) sky.retry()
    }

    fun retry() = sky.retry()

    private fun laidIn(step: Step) = step.masks.improvements(step.colour.base)[Improved.SKY]

    private fun startOf(improvement: Improvement) = starts?.find { it.improvement == improvement }?.strength

    private fun offered(): List<Offer> {
        // Not by what a finger shows, as it would be drawn anew on all of its way.
        val step = state.trail.shown
        val laid = laidIn(step)
        val subject = (sought as? Sought.Found)?.subject ?: laid?.subject
        val offers =
            Improvement.entries
                .filter { it.improved == Improved.SKY }
                .filter { it == laid?.improvement || sought == Sought.Searching || startOf(it) != null }
                .map { improvement ->
                    if (subject == null) return@map Offer(improvement, step = null)
                    if (improvement == laid?.improvement) return@map Offer(improvement, step)
                    val made =
                        step.masks.withImprovement(improvement, startOf(improvement) ?: MIDDLE, subject, state.base)
                    Offer(improvement, step.copy(masks = made.masks).takeIf { made.full == null }, made.full)
                }
        if (offers.isEmpty()) return offers
        val without = if (laid == null) step else step.copy(masks = step.masks.without(laid))
        return listOf(Offer(improvement = null, without)) + offers
    }

    private fun List<Mask>.without(laid: LaidImprovement) = filterIndexed { index, _ -> index !in laid.masks }

    /** Has the photo look as in this [offer], or no longer if it does. */
    fun choose(offer: Offer) {
        val laid = laidIn(state.trail.shown)
        val isLaid = offer.improvement == laid?.improvement
        gone = laid?.improvement?.takeIf { isLaid || offer.improvement == null }
        val step = if (isLaid) offers.firstOrNull()?.step else offer.step
        if (step != null && (laid != null || !isLaid)) state.change(step.masks)
    }

    /** That one was taken away was told. */
    fun forgetGone() {
        gone = null
    }

    /** How strong the improvement is that the photo has; null without one. */
    @Composable
    fun strength(labels: Labels): Dial? {
        val laid = laid ?: return null
        val amount =
            Amount(
                laid.strength.toDouble(),
                labels.number(laid.strength),
                // At 0 nothing would tell any more which one it is.
                range = 1.0..100.0,
                step = 1.0,
                neutral = (startOf(laid.improvement) ?: MIDDLE).toDouble(),
            )
        return Dial(stringResource(R.string.look_strength), amount) { strength ->
            val now = state.now
            val made = now.masks.withImprovement(laid.improvement, strength.roundToInt(), laid.subject, state.base)
            if (made.full == null) now.copy(masks = made.masks) else now
        }
    }

    suspend fun picture(offer: Offer): Pixels? = (offer.step ?: state.trail.shown).let { draw(it.stage) }
}

/** The longest side of a picture this large that has as many pixels as tell what suits it. */
private val Bitmap.readSide: Int
    get() = (max(width, height) * min(1.0, sqrt(READ_PIXELS / (width.toDouble() * height)))).roundToInt()

/** The improvements for the [photo] with this [key], where the server finds skies if it [findsSky]. */
@Composable
internal fun rememberImprovements(
    library: Library,
    key: Long,
    photo: Source.Ready,
    state: EditorState,
    finder: PhotoFinder,
    history: EditHistory,
    findsSky: Boolean,
): Improvements {
    val isOn by rememberUpdatedState(findsSky)
    val sky =
        remember(library, photo, state, finder) {
            SkySearch(
                finder,
                masks = { state.trail.shown.masks },
                isOn = { isOn },
                read = { sky ->
                    val cells = cellsOf(library, key, sky.map)
                    withContext(decoding) { startsOf(photo.image.run { toPixels(readSide) }, cells, Improved.SKY) }
                },
                onGone = { unlessRefused { library.serverFinding.refresh() } },
            )
        }
    val lifecycle = LocalLifecycleOwner.current
    // Nobody waits for it behind another app, and the server keeps what it has begun.
    LaunchedEffect(sky, lifecycle) { lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { sky.follow() } }
    val open = rememberSaveable(key) { mutableStateOf(Part.PHOTO) }
    val side = with(LocalDensity.current) { TileSide.roundToPx() }
    return remember(state, sky, open, history, side) {
        Improvements(state, sky, open) { history.draw(it, side) }
    }
}
