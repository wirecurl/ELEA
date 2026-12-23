package elea.android.ui.photos.viewer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.LocalMinimumInteractiveComponentSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.corrections.rememberMetadata
import elea.android.ui.people.FaceMenu
import elea.android.ui.people.PeopleEdits
import elea.android.ui.people.PhotoFace
import elea.android.ui.people.Tagged
import elea.android.ui.people.on
import elea.android.ui.people.photoFaces
import elea.android.ui.people.placeTags
import elea.android.ui.people.rememberFaceActions
import elea.android.ui.people.shared
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.store.Library
import kotlin.math.roundToInt

/** The room between a frame and its tag. */
private val Gap = 6.dp

/** The room the viewer's bars keep to the edge of the screen, and tags to the bars; and how high the upper bar is. */
private val Margin = 12.dp
private val UpperBar = 60.dp

/** The smallest side of a frame that is itself what is tapped. */
private val Target = 48.dp

/** Whose tag comes first: those with a name, then those who may have one. */
private val PhotoFace.rank: Int get() =
    if (name != null) {
        0
    } else if (guess != null) {
        1
    } else {
        2
    }

/**
 * Who is who in the photo that is shown at [place]: a frame around each face with a tag that opens what can be done about
 * it, once the user asked [state] for them. [onMove] is null where frames cannot be moved.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun FaceTags(
    state: ViewerState,
    library: Library,
    key: Long,
    isShared: Boolean,
    /** Only that photo is worth asking the server about. */
    isCurrent: Boolean,
    edits: PeopleEdits,
    labels: Labels,
    place: () -> Rect,
    onMove: ((Long) -> Unit)?,
) {
    val seen by remember(library, key) { library.faces(key) }.collectAsStateWithLifecycle(emptyList())
    val metadata by rememberMetadata(library, key.takeIf { isCurrent })
    val all =
        photoFaces(seen, metadata?.faces.orEmpty(), edits.denied)
            .mapNotNull { face -> face.seen.place?.let { face to it } }
            .sortedWith(compareBy({ (_, area) -> area.left }, { (_, area) -> area.top }))
    val shown = all.filter { (face) -> state.names || face.seen.face.key == state.pointed }
    val insets = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout)
    val (mark, edge) = EleaTheme.colors.let { it.mark to it.markEdge }
    Layout(
        content = {
            shown.forEach { (face) ->
                key(face.seen.id) {
                    val label = face.label(all.indexOfFirst { (other) -> other === face }, all.size, labels)
                    FaceButton(face, isShared, edits, onMove) { Tag(face.text(), label, it) }
                    FaceButton(face, isShared, edits, onMove) { Frame(label, it) }
                }
            }
        },
        Modifier.fillMaxSize().drawBehind {
            val photo = place()
            shown.forEach { (face, area) ->
                area.on(photo).shared(photo)?.let { drawFrame(it, mark, edge, isDashed = face.name == null) }
            }
        },
    ) { measurables, constraints ->
        val photo = place()
        val screen = Rect(0f, 0f, constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat())
        val visible = photo.shared(screen)
        val bounds = visible?.shared(clearOf(insets, layoutDirection, screen.size, state.barsHeight)) ?: visible
        val tags = shown.indices.map { measurables[2 * it].measure(Constraints(maxWidth = constraints.maxWidth)) }
        // Those the zoom moved out of view have neither.
        val inView =
            shown.indices.mapNotNull { index ->
                shown[index]
                    .second
                    .on(photo)
                    .shared(photo)
                    ?.takeIf(screen::overlaps)
                    ?.let { index to it }
            }
        val places =
            if (bounds == null) {
                emptyList()
            } else {
                val tagged =
                    inView.map { (index, frame) ->
                        val size = Size(tags[index].width.toFloat(), tags[index].height.toFloat())
                        Tagged(frame, size, shown[index].first.rank)
                    }
                placeTags(tagged, bounds, Gap.toPx())
            }
        val placeables =
            places.mapIndexed { at, tag ->
                val (index, frame) = inView[at]
                if (tag != null) return@mapIndexed Triple(tags[index], tag, Float.MAX_VALUE)
                val button = frame.atLeast(Target.toPx())
                val size = Constraints.fixed(button.width.roundToInt(), button.height.roundToInt())
                // A small face in front of a large one stays within reach.
                Triple(measurables[2 * index + 1].measure(size), button, -frame.width * frame.height)
            }
        layout(constraints.maxWidth, constraints.maxHeight) {
            placeables.forEach { (placeable, at, layer) ->
                placeable.place(at.left.roundToInt(), at.top.roundToInt(), layer)
            }
        }
    }
}

/** What the viewer's bars leave of a [screen] this large. */
private fun Density.clearOf(
    insets: WindowInsets,
    direction: LayoutDirection,
    screen: Size,
    barsHeight: Int,
): Rect =
    Rect(
        insets.getLeft(this, direction) + Margin.toPx(),
        insets.getTop(this) + (Margin * 2 + UpperBar).toPx(),
        screen.width - insets.getRight(this, direction) - Margin.toPx(),
        screen.height - insets.getBottom(this) - (Margin * 2).toPx() - barsHeight,
    )

/** Grown around its middle until no side is shorter than [side]. */
private fun Rect.atLeast(side: Float): Rect {
    val (across, down) = maxOf(width, side) to maxOf(height, side)
    return Rect(Offset(center.x - across / 2, center.y - down / 2), Size(across, down))
}

@Composable
private fun PhotoFace.text(): String =
    name ?: guess?.let { stringResource(R.string.people_is_this, it.name) } ?: stringResource(R.string.person_add_name)

/** What it is called to those who cannot see which face it is at. */
@Composable
private fun PhotoFace.label(
    index: Int,
    count: Int,
    labels: Labels,
): String =
    if (rank < 2) {
        text()
    } else {
        stringResource(R.string.face_tag_unnamed, labels.number(index + 1), labels.number(count))
    }

/** What of a face is tapped for what can be done about it. */
@Composable
private fun FaceButton(
    face: PhotoFace,
    isShared: Boolean,
    edits: PeopleEdits,
    onMove: ((Long) -> Unit)?,
    button: @Composable (onClick: () -> Unit) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    val actions = rememberFaceActions(face, isShared, edits)
    Box(propagateMinConstraints = true) {
        // The touch reaches beyond what is this small, while a larger one would keep the tags next to it away.
        CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides Dp.Unspecified) {
            button { open = true }
        }
        FaceMenu(open, actions, onPoint = null, onMove) { open = false }
    }
}

@Composable
private fun Tag(
    text: String,
    label: String,
    onClick: () -> Unit,
) = Surface(
    onClick,
    Modifier.semantics { contentDescription = label },
    shape = CircleShape,
    color = MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.94f),
    contentColor = MaterialTheme.colorScheme.onSurface,
    shadowElevation = 2.dp,
) {
    Text(
        text,
        Modifier.padding(horizontal = 12.dp, vertical = 7.dp).widthIn(max = 160.dp),
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.labelLarge,
    )
}

/** A face without room for a tag, tapped itself. */
@Composable
private fun Frame(
    label: String,
    onClick: () -> Unit,
) = Box(
    Modifier
        .clip(MaterialTheme.shapes.small)
        .clickable(role = Role.Button, onClick = onClick)
        .semantics { contentDescription = label },
)

/** A frame around [area] on a photo, a [mark] with an [edge] so that it shows on any. */
internal fun DrawScope.drawFrame(
    area: Rect,
    mark: Color,
    edge: Color,
    isDashed: Boolean,
    width: Dp = 1.5.dp,
) {
    val corner = CornerRadius(minOf(8.dp.toPx(), area.minDimension / 4))
    val dashes = if (isDashed) PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx())) else null
    val wide = Stroke((width + 2.dp).toPx(), pathEffect = dashes)
    drawRoundRect(edge, area.topLeft, area.size, corner, wide)
    drawRoundRect(mark, area.topLeft, area.size, corner, Stroke(width.toPx(), pathEffect = dashes))
}
