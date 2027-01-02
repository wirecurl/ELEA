package elea.android.ui.photos.edit

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.core.MAX_STRAIGHTEN
import kotlin.math.abs
import kotlin.math.roundToInt

private val DegreeWidth = 9.dp

/** So close to level it is level, which a finger alone would hardly meet. */
private const val LEVEL = 0.4

private const val MOST = MAX_STRAIGHTEN.toFloat()

/**
 * A ruler of degrees that is drawn past its middle, with a tick for each and a stronger one where it is level. [beside]
 * stands next to its number.
 */
@Composable
internal fun Ruler(
    degrees: Double,
    text: String,
    onBegin: () -> Unit,
    onChange: (Double) -> Double,
    onEnd: () -> Unit,
    modifier: Modifier = Modifier,
    beside: @Composable () -> Unit = {},
) {
    val label = stringResource(R.string.edit_straighten)
    val level = stringResource(R.string.edit_level)
    val haptics = LocalHapticFeedback.current
    val now by rememberUpdatedState(degrees)
    val begin by rememberUpdatedState(onBegin)
    val change by rememberUpdatedState(onChange)
    val end by rememberUpdatedState(onEnd)
    val lines = MaterialTheme.colorScheme.onSurfaceVariant
    val pointer = MaterialTheme.colorScheme.primary
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Spacer(Modifier.weight(1f))
            TextButton(
                {
                    onBegin()
                    val _ = onChange(0.0)
                    onEnd()
                },
                Modifier.widthIn(min = 72.dp).semantics { contentDescription = level },
                enabled = degrees != 0.0,
            ) {
                Text(text, style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"))
            }
            Box(Modifier.weight(1f)) { beside() }
        }
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(48.dp)
                .semantics {
                    contentDescription = label
                    stateDescription = text
                    progressBarRangeInfo =
                        ProgressBarRangeInfo(degrees.toFloat(), -MOST..MOST, steps = 2 * MOST.toInt() - 1)
                    setProgress { target ->
                        onBegin()
                        val _ = onChange(target.toDouble())
                        onEnd()
                        true
                    }
                }.pointerInput(Unit) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        var turned = 0f
                        val drag =
                            awaitHorizontalTouchSlopOrCancellation(down.id) { event, over ->
                                event.consume()
                                turned = over
                            } ?: return@awaitEachGesture
                        val start = now
                        var last = start
                        begin()
                        val turn = {
                            val next = change(levelled(start - turned / DegreeWidth.toPx()))
                            EACH_DEGREE.tick(last, next)?.let(haptics::performHapticFeedback)
                            last = next
                        }
                        turn()
                        horizontalDrag(drag.id) {
                            turned += it.positionChange().x
                            it.consume()
                            turn()
                        }
                        end()
                    }
                },
        ) {
            val gap = DegreeWidth.toPx()
            val middle = size.width / 2
            for (degree in -MOST.toInt()..MOST.toInt()) {
                val x = middle + (degree - degrees.toFloat()) * gap
                val away = abs(x - middle) / middle
                if (away > 1) continue
                val height = if (degree % 5 == 0) 20.dp else 12.dp
                val top = (size.height - height.toPx()) / 2
                val width = if (degree % 5 == 0) 2.dp else 1.dp
                drawLine(
                    lines,
                    Offset(x, top),
                    Offset(x, top + height.toPx()),
                    width.toPx(),
                    StrokeCap.Round,
                    alpha = 1 - away * away,
                )
            }
            drawLine(
                pointer,
                Offset(middle, 6.dp.toPx()),
                Offset(middle, size.height - 6.dp.toPx()),
                3.dp.toPx(),
                StrokeCap.Round,
            )
        }
    }
}

/** The angle a finger is at in tenths of a degree, and level when it is almost. */
internal fun levelled(degrees: Double): Double =
    if (abs(degrees) < LEVEL) 0.0 else ((degrees * 10).roundToInt() / 10.0).coerceIn(-MAX_STRAIGHTEN, MAX_STRAIGHTEN)

private val EACH_DEGREE = Marks(-MAX_STRAIGHTEN..MAX_STRAIGHTEN, every = 1.0)
