package elea.android.ui.theme

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween

/**
 * How things move. Compose runs all of it at once when the user removed animations in the system's accessibility
 * settings.
 */
object Motion {
    /** The web app's `--ease-standard`: off quickly, then settling for long. */
    private val Emphasized = CubicBezierEasing(0.2f, 0f, 0f, 1f)

    /** A page comes in from the side. */
    fun <T> page(): FiniteAnimationSpec<T> = tween(360, easing = Emphasized)

    /** A control changes its size, colour or place. */
    fun <T> control(): FiniteAnimationSpec<T> = tween(220, easing = Emphasized)

    /** Something rises to the finger that holds it, a little too far at first. */
    fun <T> lift(): FiniteAnimationSpec<T> = spring(dampingRatio = 0.6f, stiffness = 500f)

    /** One thing takes the place of another: the old one goes first. */
    fun <T> fadeIn(): FiniteAnimationSpec<T> = tween(180, delayMillis = 60)

    fun <T> fadeOut(): FiniteAnimationSpec<T> = tween(90)
}
