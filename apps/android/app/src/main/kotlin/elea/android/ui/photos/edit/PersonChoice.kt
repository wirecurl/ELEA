package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Paint
import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.IconAction
import elea.android.ui.theme.EleaTheme
import elea.engine.CropBox
import elea.engine.PhotoDraft
import kotlin.math.roundToInt

/** Upright, as most people are. */
private val CutSize = DpSize(60.dp, 80.dp)
private val LetterSize = 24.dp

/** How much of the colour of a mask those have who can be chosen, and those who cannot. */
private const val CLEAR = 0.7f
private const val FAINT = 0.2f

/** The persons of a photo while one of them is to be chosen for a mask, by a tap on the photo or on a cut-out. */
@Immutable
internal class PersonChoice(
    /** From left to right as the photo lies, which their letters follow. */
    val persons: List<Choosable>,
    /** Whether all but the chosen one is to be the mask. */
    val isAround: Boolean,
    private val onChoose: (FoundPerson) -> Unit,
    val onStop: () -> Unit,
) : StageTool {
    class Choosable(
        val person: FoundPerson,
        /** Around them, in the photo as it lies. */
        val frame: CropBox,
        /** Whether the masks of the photo can be of them, too. */
        val isFree: Boolean,
    )

    fun choose(one: Choosable) {
        if (one.isFree) onChoose(one.person)
    }

    override val takesAll: Boolean get() = true

    override fun strokeAt(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Stroke? = null

    override fun tap(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Boolean {
        val tapped = if (at in map) persons.map { it.person }.at(map.placeAt(at)) else null
        persons.find { it.person === tapped }?.let(::choose)
        return true
    }
}

/** Those the [search] found in the photo of [state], for a mask of the [tool]; null while nobody is to be chosen. */
internal fun choiceOf(
    search: SubjectSearch,
    tool: MaskTool,
    state: EditorState,
): PersonChoice? {
    val choice = search.choice ?: return null
    val draft = state.draft
    val joins = choice.wanted.joining != null
    val persons =
        choice.persons
            .map { PersonChoice.Choosable(it, it.person.frameIn(draft), tool.fullFor(it.subject, joins) == null) }
            .sortedBy { it.frame.centreX }
    return PersonChoice(persons, choice.wanted.kind.isAround, { search.choose(tool, it) }, { search.drop() })
}

/** Tints over the photo of a [PhotoStage] who can be chosen, and names each with their letter. */
@Composable
internal fun PersonStage(
    state: EditorState,
    choice: PersonChoice,
    zoom: StageZoom,
    modifier: Modifier = Modifier,
) = Box(modifier.clipToBounds()) {
    if (state.compares || state.room.isEmpty) return@Box
    val masked = EleaTheme.colors.masked
    val paint = remember { Paint(Paint.FILTER_BITMAP_FLAG) }
    Canvas(Modifier.fillMaxSize()) {
        val placement = zoom.placementOf(state)
        val crop = placement.rectOf(state.draft.crop)
        clipRect(crop.left, crop.top, crop.right, crop.bottom) {
            for (one in choice.persons) {
                paint.color = masked.copy(alpha = if (one.isFree) CLEAR else FAINT).toArgb()
                drawArea(one.person.tint, state, placement, paint)
            }
        }
    }
    choice.persons.forEachIndexed { index, one ->
        val middle = one.person.middle ?: return@forEachIndexed
        val map = StageMap(state.draft, zoom.placementOf(state))
        val at = map.pointOf(middle)
        if (at in map) {
            PersonLetter(
                index,
                Modifier.offset {
                    val half = LetterSize.toPx() / 2
                    IntOffset((at.x - half).roundToInt(), (at.y - half).roundToInt())
                },
            )
        }
    }
}

/** As on the photo and below it. A screen reader has it from the name of the cut-out. */
@Composable
internal fun PersonLetter(
    index: Int,
    modifier: Modifier = Modifier,
    size: Dp = LetterSize,
) = Box(
    modifier.size(size).background(EleaTheme.colors.markEdge, CircleShape).clearAndSetSemantics {},
    Alignment.Center,
) {
    val height = with(LocalDensity.current) { (size * 0.55f).toSp() }
    Text(
        letterOf(index),
        color = EleaTheme.colors.mark,
        fontSize = height,
        fontWeight = FontWeight.Medium,
        // That of the theme grows with the size of text the user set, out of the circle.
        lineHeight = height,
        maxLines = 1,
    )
}

/** In place of the controls of the masks: a cut-out of each person from the [photo], and what to know before. */
@Composable
internal fun PersonCuts(
    choice: PersonChoice,
    photo: Bitmap,
    draft: PhotoDraft,
) = Column(Modifier.padding(bottom = 8.dp), Arrangement.spacedBy(4.dp)) {
    Row(Modifier.padding(start = 24.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            stringResource(if (choice.isAround) R.string.edit_persons_leave else R.string.edit_persons_choose),
            Modifier.weight(1f),
            style = MaterialTheme.typography.bodyMedium,
        )
        IconAction(R.drawable.lucide_x, stringResource(R.string.edit_persons_stop), onClick = choice.onStop)
    }
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 20.dp)) {
        choice.persons.forEachIndexed { index, one ->
            val place = stringResource(one.frame.sideOf(draft))
            val name = stringResource(R.string.edit_persons_name, letterOf(index), place)
            Box(
                Modifier
                    .alpha(if (one.isFree) 1f else 0.4f)
                    .clip(MaterialTheme.shapes.medium)
                    .clickable(one.isFree, role = Role.Button) { choice.choose(one) }
                    .semantics { contentDescription = name }
                    .padding(4.dp),
            ) {
                CutOut(photo, one.frame, draft)
                PersonLetter(index, Modifier.align(Alignment.BottomStart).padding(2.dp))
            }
        }
    }
    val isFull = choice.persons.any { !it.isFree }
    Text(
        stringResource(if (isFull) R.string.edit_persons_full else R.string.edit_persons_limit),
        Modifier.padding(horizontal = 24.dp),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
}

/** In which third of the photo of a [draft] it is. */
@StringRes
internal fun CropBox.sideOf(draft: PhotoDraft): Int {
    val part = centreX / draft.frame.width
    return when {
        part < 1 / 3.0 -> R.string.edit_persons_left
        part > 2 / 3.0 -> R.string.edit_persons_right
        else -> R.string.edit_persons_middle
    }
}

/** What is in a [frame] of the [photo] as a [draft] turns it, without its light and colour. */
@Composable
internal fun CutOut(
    photo: Bitmap,
    frame: CropBox,
    draft: PhotoDraft,
    size: DpSize = CutSize,
) {
    val paint = remember { Paint(Paint.FILTER_BITMAP_FLAG) }
    val beside = MaterialTheme.colorScheme.surfaceContainerHighest
    Canvas(Modifier.size(size).clip(MaterialTheme.shapes.small).background(beside)) {
        val cut = frame.cutOut((this.size.width / this.size.height).toDouble())
        val placement = Placement.of(cut, Rect(Offset.Zero, this.size))
        val lie = Lie.whole(photo.width, photo.height).placed(matrixOf(draft.edit, draft, placement), draft.size)
        drawContext.canvas.nativeCanvas.drawBitmap(photo, lie, paint)
    }
}
