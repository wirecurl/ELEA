package elea.android.ui.photos.edit

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.AssistChip
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.IconSwitch
import elea.android.ui.components.Named
import elea.android.ui.photos.ItemText
import elea.android.ui.photos.Labels
import elea.core.Full
import elea.core.Joining
import elea.core.MOST_MASKS
import elea.core.MOST_PARTS
import elea.core.MOST_SHAPES
import elea.core.Mask
import elea.core.MaskKind
import elea.core.ShapeName
import elea.core.SubjectKind

private val MaskKind.icon: Int
    @DrawableRes
    get() =
        when (this) {
            MaskKind.GRADIENT -> R.drawable.lucide_square_axis_horizontal
            MaskKind.CIRCLE -> R.drawable.lucide_circle_dashed
            MaskKind.BRUSH -> R.drawable.lucide_brush
            MaskKind.SUBJECT -> R.drawable.lucide_square_user
            MaskKind.BACKGROUND -> R.drawable.lucide_wallpaper
            MaskKind.SKY -> R.drawable.lucide_cloud
            MaskKind.AROUND_SKY -> R.drawable.lucide_mountain
            MaskKind.PERSON -> R.drawable.lucide_user
            MaskKind.AROUND_PERSON -> R.drawable.lucide_user_x
            MaskKind.EVERYONE -> R.drawable.lucide_users
            MaskKind.AROUND_EVERYONE -> R.drawable.lucide_wallpaper
        }

private val Joining.icon: Int
    @DrawableRes
    get() =
        when (this) {
            Joining.ADD -> R.drawable.lucide_squares_unite
            Joining.SUBTRACT -> R.drawable.lucide_squares_subtract
            Joining.WITHIN -> R.drawable.lucide_squares_intersect
        }

private val Joining.label: Int
    @StringRes
    get() =
        when (this) {
            Joining.ADD -> R.string.edit_shape_add
            Joining.SUBTRACT -> R.string.edit_shape_subtract
            Joining.WITHIN -> R.string.edit_shape_within
        }

/** What a chip says beside the icon for what the shape does. */
@Composable
private fun ShapeName.short(labels: Labels): String {
    val kind = stringResource(kind.label)
    val name = number?.let { stringResource(R.string.edit_mask_name, kind, labels.number(it)) } ?: kind
    return if (isAround) stringResource(R.string.edit_shape_around, name) else name
}

@Composable
private fun ShapeName.told(labels: Labels): String {
    val name = short(labels)
    return joining?.let { stringResource(R.string.edit_shape_name, stringResource(it.label), name) } ?: name
}

/** Why there can be no more. */
@Composable
internal fun Full.told(labels: Labels) =
    when (this) {
        Full.MASKS -> stringResource(R.string.edit_masks_most, labels.number(MOST_MASKS))
        Full.PARTS -> stringResource(R.string.edit_shapes_most, labels.number(MOST_PARTS + 1))
        Full.SHAPES -> stringResource(R.string.edit_shapes_most_all, labels.number(MOST_SHAPES))
        Full.SUBJECTS -> stringResource(R.string.edit_subjects_most)
        Full.OTHER_SUBJECT -> stringResource(R.string.edit_subject_other)
    }

@Composable
internal fun MaskRow(
    tool: MaskTool,
    joins: Boolean,
    subjects: SubjectOffer?,
    labels: Labels,
    chips: @Composable (Modifier) -> Unit,
) = Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
    chips(Modifier.weight(1f))
    MaskActions(tool, joins, subjects, labels)
}

/**
 * Where there is one row for both: the shapes of the chosen mask if it has several, beside a chip that leads back and
 * does not roll away with them.
 */
@Composable
internal fun MaskChoice(
    tool: MaskTool,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    val count = tool.shapeNames.size
    var showsMasks by remember(tool.index, count) { mutableStateOf(false) }
    if (count < 2 || showsMasks) return MaskChips(tool, labels, modifier) { showsMasks = false }
    Row(modifier, Arrangement.spacedBy(8.dp)) {
        val back = stringResource(R.string.edit_masks_back)
        Named(back, Modifier.padding(start = 16.dp)) {
            AssistChip({ showsMasks = true }, { EleaIcon(R.drawable.lucide_arrow_left, back, size = 18.dp) })
        }
        ShapeChips(tool, labels, Modifier.weight(1f), inset = 0.dp)
    }
}

@Composable
internal fun MaskChips(
    tool: MaskTool,
    labels: Labels,
    modifier: Modifier = Modifier,
    onChoose: () -> Unit = {},
) = ChipRow(modifier) { room ->
    val resources = LocalResources.current
    tool.names.forEachIndexed { index, name ->
        IconChip(
            name.told(resources, labels),
            name.kind.icon,
            index == tool.index,
            Modifier.inSight(index == tool.index, room),
        ) {
            tool.choose(index)
            onChoose()
        }
    }
}

/** The shapes of the chosen mask, each with what it does to those before it. */
@Composable
internal fun ShapeChips(
    tool: MaskTool,
    labels: Labels,
    modifier: Modifier = Modifier,
    inset: Dp = ChipInset,
) = ChipRow(modifier, inset) { room ->
    tool.shapeNames.forEachIndexed { index, name ->
        val isChosen = index == tool.shape
        val icon = name.joining?.icon ?: name.kind.icon
        IconChip(name.short(labels), icon, isChosen, Modifier.inSight(isChosen, room), name.told(labels)) {
            tool.chooseShape(index)
        }
    }
}

private val ChipInset = 12.dp

/** The [chips] begin after an [inset] and are told how much room there is for them. */
@Composable
private fun ChipRow(
    modifier: Modifier,
    inset: Dp = ChipInset,
    chips: @Composable (Int) -> Unit,
) {
    var room by remember { mutableIntStateOf(0) }
    Row(
        modifier
            .onSizeChanged { room = it.width }
            .horizontalScroll(rememberScrollState())
            .padding(start = inset, end = ChipInset)
            .selectableGroup(),
    ) { chips(room) }
}

/** For a chip that stays in sight while it [is chosen][isChosen], whatever [room] the icons beside the row leave. */
@Composable
private fun Modifier.inSight(
    isChosen: Boolean,
    room: Int,
): Modifier {
    val place = remember { BringIntoViewRequester() }
    LaunchedEffect(isChosen, room) { if (isChosen) place.bringIntoView() }
    return bringIntoViewRequester(place).padding(horizontal = 4.dp)
}

/** That of the text beside it, for blue would look chosen. */
private val IconColour @Composable get() = MaterialTheme.colorScheme.onSurfaceVariant

@Composable
internal fun IconChip(
    text: String,
    @DrawableRes icon: Int,
    isChosen: Boolean,
    modifier: Modifier = Modifier,
    /** What a screen reader says. */
    told: String = text,
    onChoose: () -> Unit,
) = FilterChip(
    isChosen,
    onChoose,
    { Text(text, Modifier.semantics { contentDescription = told }, maxLines = 1) },
    modifier,
    leadingIcon = { EleaIcon(icon, null, size = FilterChipDefaults.IconSize) },
    colors = FilterChipDefaults.filterChipColors(iconColor = IconColour),
)

@Composable
internal fun RowScope.MaskActions(
    tool: MaskTool,
    joins: Boolean,
    subjects: SubjectOffer?,
    labels: Labels,
) {
    val mask = tool.mask
    if (mask != null) {
        IconSwitch(R.drawable.lucide_eye, stringResource(R.string.edit_mask_area), tool.showsArea) { tool.showArea(it) }
        IconSwitch(R.drawable.lucide_brush, stringResource(R.string.edit_brush), tool.paints) { tool.paint(it) }
        MoreOfMask(tool, mask, labels)
    }
    AddMask(tool, joins && mask != null, subjects, labels)
}

/**
 * Adds a mask, or where it [joins] them a shape of the chosen one. What that is to do comes first and then its kind, in
 * the same menu, for which there is no room beside it.
 */
@Composable
private fun AddMask(
    tool: MaskTool,
    joins: Boolean,
    subjects: SubjectOffer?,
    labels: Labels,
) {
    var isOpen by remember { mutableStateOf(false) }
    var joining: Joining? by remember { mutableStateOf(null) }
    val full = tool.full
    val canAdd = full == null || (joins && tool.fullOfShapes == null)
    val search = subjects?.search
    val add: (MaskKind) -> Unit = { kind ->
        isOpen = false
        when (kind) {
            MaskKind.GRADIENT, MaskKind.CIRCLE -> tool.add(kind, joining)

            MaskKind.BRUSH -> tool.beginBrush(joining)

            MaskKind.SUBJECT, MaskKind.BACKGROUND, MaskKind.SKY, MaskKind.AROUND_SKY,
            MaskKind.PERSON, MaskKind.AROUND_PERSON, MaskKind.EVERYONE, MaskKind.AROUND_EVERYONE,
            -> search?.add(tool, kind, joining)
        }
    }
    Box {
        val name = if (canAdd) stringResource(R.string.edit_mask_add) else checkNotNull(full).told(labels)
        IconAction(R.drawable.lucide_plus, name, enabled = canAdd) {
            joining = null
            isOpen = true
        }
        DropdownMenu(isOpen, onDismissRequest = { isOpen = false }) {
            val chosen = joining
            if (chosen != null) {
                val title = stringResource(chosen.label)
                Entry(
                    title,
                    R.drawable.lucide_chevron_left,
                    Modifier.semantics { paneTitle = title },
                    told = stringResource(R.string.edit_shape_back, title),
                ) { joining = null }
                HorizontalDivider()
                Kinds(tool, isEnabled = true, subjects, chosen, labels, add)
                return@DropdownMenu
            }
            if (joins) MenuTitle(full?.told(labels) ?: stringResource(R.string.edit_mask_new))
            Kinds(tool, isEnabled = full == null, subjects, joining = null, labels, add)
            if (!joins) return@DropdownMenu
            HorizontalDivider()
            MenuTitle(tool.fullOfShapes?.told(labels) ?: stringResource(R.string.edit_mask_this))
            Joining.entries.forEach {
                val leads = R.drawable.lucide_chevron_right
                Entry(stringResource(it.label), it.icon, enabled = tool.fullOfShapes == null, trailing = leads) {
                    joining = it
                }
            }
        }
    }
}

/** What a mask can be, or for a [joining] a further shape of one. */
@Composable
private fun Kinds(
    tool: MaskTool,
    isEnabled: Boolean,
    subjects: SubjectOffer?,
    joining: Joining?,
    labels: Labels,
    onChoose: (MaskKind) -> Unit,
) = MaskKind.entries.forEach { kind ->
    val finds = kind.finds
    val isOn = finds == null || (subjects?.kinds?.get(finds) ?: return@forEach)
    when {
        // Taking away what is around something is keeping only that, and the other way round.
        kind.isAround && joining != null && joining != Joining.ADD -> {}

        // Said once for both.
        finds != null && !isOn -> {
            if (joining == null && !kind.isAround) Blocked(kind, stringResource(finds.off))
        }

        else -> {
            val full = finds?.takeIf { isEnabled }?.let { tool.fullFor(it, joining != null) }
            if (full != null) return@forEach Blocked(kind, full.told(labels))
            Entry(stringResource(kind.label), kind.icon, enabled = isEnabled) { onChoose(kind) }
        }
    }
}

/** What to tell who can turn it on. */
private val SubjectKind.off: Int
    @StringRes
    get() =
        when (this) {
            SubjectKind.SUBJECT -> R.string.edit_subject_off

            // The models for the sky find persons, too.
            SubjectKind.SKY, SubjectKind.PERSON, SubjectKind.EVERYONE -> R.string.edit_sky_off
        }

/** One that there cannot be, and why. */
@Composable
private fun Blocked(
    kind: MaskKind,
    reason: String,
) = DropdownMenuItem(
    text = { ItemText(stringResource(kind.label), reason) },
    onClick = {},
    leadingIcon = { EleaIcon(kind.icon, null, size = 20.dp) },
    enabled = false,
)

@Composable
private fun MoreOfMask(
    tool: MaskTool,
    mask: Mask,
    labels: Labels,
) {
    var isOpen by remember { mutableStateOf(false) }
    val close = { change: () -> Unit ->
        isOpen = false
        change()
    }
    Box {
        IconAction(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.more_actions)) { isOpen = true }
        DropdownMenu(isOpen, onDismissRequest = { isOpen = false }) {
            val shape = tool.shapeNames.takeIf { it.size > 1 && tool.alone != null }?.getOrNull(tool.shape)
            if (shape != null) {
                OfShape(tool, shape, labels, close)
                HorizontalDivider()
                MenuTitle(stringResource(R.string.edit_mask_whole))
            }
            // The name of a background says it already.
            val isInverted = mask.inverted && !mask.kind.isAround
            Entry(stringResource(R.string.edit_mask_invert), R.drawable.lucide_contrast, isOn = isInverted) {
                close(tool::invert)
            }
            val canCopy = tool.fullForCopy == null
            Entry(stringResource(R.string.edit_mask_duplicate), R.drawable.lucide_copy, enabled = canCopy) {
                close(tool::duplicate)
            }
            Entry(stringResource(R.string.edit_mask_delete), R.drawable.lucide_trash) { close(tool::delete) }
        }
    }
}

/** What becomes of the chosen [shape] of several. The first one goes with its mask. */
@Composable
private fun ColumnScope.OfShape(
    tool: MaskTool,
    shape: ShapeName,
    labels: Labels,
    onClose: (() -> Unit) -> Unit,
) {
    MenuTitle(shape.told(labels))
    if (shape.joining != null) {
        Joining.entries.forEach {
            Entry(stringResource(it.label), it.icon, isOn = shape.joining == it) { onClose { tool.join(it) } }
        }
    }
    val isInverted = tool.alone?.inverted == true && !shape.kind.isAround
    Entry(stringResource(R.string.edit_shape_invert), R.drawable.lucide_contrast, isOn = isInverted) {
        onClose(tool::invertShape)
    }
    if (shape.joining != null) {
        Entry(stringResource(R.string.edit_shape_delete), R.drawable.lucide_trash) { onClose(tool::deleteShape) }
    }
}

@Composable
private fun MenuTitle(text: String) =
    Text(
        text,
        Modifier.padding(horizontal = 12.dp, vertical = 8.dp).semantics { heading() },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.labelMedium,
    )

/** An entry of a menu, with a tick where it [is on][isOn]. */
@Composable
private fun Entry(
    text: String,
    @DrawableRes icon: Int,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    isOn: Boolean? = null,
    told: String = text,
    @DrawableRes trailing: Int = R.drawable.lucide_check,
    onClick: () -> Unit,
) = DropdownMenuItem(
    text = { Text(text, Modifier.semantics { contentDescription = told }) },
    onClick = onClick,
    if (isOn == null) modifier else modifier.semantics { selected = isOn },
    leadingIcon = { EleaIcon(icon, null, size = 20.dp) },
    trailingIcon = { if (isOn == true || trailing != R.drawable.lucide_check) EleaIcon(trailing, null, size = 20.dp) },
    enabled = enabled,
)
