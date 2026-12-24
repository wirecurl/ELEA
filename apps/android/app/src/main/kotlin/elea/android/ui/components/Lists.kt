package elea.android.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R

/** Rows and forms stay this narrow on a tablet, where wider ones are hard to read across. */
private val ReadableWidth = 640.dp

private val GroupCorner = 24.dp
private val GroupShape = RoundedCornerShape(GroupCorner)
private val RowShape = RoundedCornerShape(6.dp)

/** Centres what does not use the width of a tablet. */
@Composable
fun Readable(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    Box(modifier.fillMaxWidth(), Alignment.TopCenter) {
        Box(Modifier.widthIn(max = ReadableWidth)) { content() }
    }
}

/** Rows that belong together, one card cut into pieces, under a quiet [label]. */
@Composable
fun RowGroup(
    modifier: Modifier = Modifier,
    label: String? = null,
    rows: @Composable () -> Unit,
) {
    Readable(modifier) {
        Column(Modifier.padding(horizontal = 12.dp)) {
            label?.let { GroupLabel(it) }
            Column(Modifier.clip(GroupShape), Arrangement.spacedBy(2.dp)) { rows() }
        }
    }
}

@Composable
private fun GroupLabel(label: String) =
    Text(
        label,
        Modifier.padding(start = 16.dp, top = 24.dp, end = 16.dp, bottom = 10.dp).semantics { heading() },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.titleSmall,
    )

/** A [RowGroup] whose rows are made as they come into view, one for each of [items], which [key] tells apart. */
fun <T> LazyListScope.rowGroup(
    label: String,
    items: List<T>,
    key: (T) -> Any,
    row: @Composable (T) -> Unit,
) {
    item { Readable { Box(Modifier.fillMaxWidth().padding(horizontal = 12.dp)) { GroupLabel(label) } } }
    itemsIndexed(items, { _, item -> key(item) }) { index, item ->
        val top = if (index == 0) GroupCorner else 0.dp
        val bottom = if (index == items.lastIndex) GroupCorner else 0.dp
        Readable(Modifier.padding(horizontal = 12.dp).padding(bottom = 2.dp)) {
            Box(Modifier.clip(RoundedCornerShape(top, top, bottom, bottom))) { row(item) }
        }
    }
}

/** A row of a [RowGroup]. With [onClick] it is a button, and with [leadsOn] it shows that it opens something. */
@Composable
fun GroupRow(
    title: String,
    modifier: Modifier = Modifier,
    @DrawableRes icon: Int? = null,
    summary: String? = null,
    color: Color = LocalContentColor.current,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    leadsOn: Boolean = true,
    onClick: (() -> Unit)? = null,
) {
    RowFrame(
        modifier,
        if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier,
    ) {
        leading?.invoke()
        icon?.let { EleaIcon(it, null, tint = color) }
        RowText(title, summary, color)
        trailing?.invoke()
        if (onClick != null && leadsOn) {
            val quiet = MaterialTheme.colorScheme.onSurfaceVariant
            EleaIcon(R.drawable.lucide_chevron_right, null, size = 18.dp, tint = quiet)
        }
    }
}

/** A line of information that opens more about what it tells. */
@Composable
fun TellingLine(
    text: String,
    modifier: Modifier = Modifier,
    @DrawableRes icon: Int? = null,
    onClick: () -> Unit,
) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        modifier
            .clip(RowShape)
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        icon?.let { EleaIcon(it, null, size = 16.dp, tint = quiet) }
        Text(
            text,
            Modifier.weight(1f, fill = false),
            color = quiet,
            style = MaterialTheme.typography.bodyMedium,
        )
        EleaIcon(R.drawable.lucide_chevron_right, null, size = 16.dp, tint = quiet)
    }
}

/** A row of a [RowGroup] that turns something on and off. The whole row switches, so TalkBack reads its text with it. */
@Composable
fun SwitchRow(
    title: String,
    checked: Boolean,
    modifier: Modifier = Modifier,
    summary: String? = null,
    onChange: (Boolean) -> Unit,
) {
    ToggleRow(title, summary, checked, Role.Switch, modifier, onChange) {
        Switch(checked, onCheckedChange = null)
    }
}

/** A row of a [RowGroup] to choose, several at a time. */
@Composable
fun CheckRow(
    title: String,
    summary: String,
    checked: Boolean,
    modifier: Modifier = Modifier,
    onChange: (Boolean) -> Unit,
) {
    ToggleRow(title, summary, checked, Role.Checkbox, modifier, onChange) {
        Checkbox(checked, onCheckedChange = null)
    }
}

@Composable
private fun ToggleRow(
    title: String,
    summary: String?,
    checked: Boolean,
    role: Role,
    modifier: Modifier,
    onChange: (Boolean) -> Unit,
    control: @Composable () -> Unit,
) {
    RowFrame(modifier, Modifier.toggleable(checked, role = role, onValueChange = onChange)) {
        RowText(title, summary)
        control()
    }
}

@Composable
private fun RowFrame(
    modifier: Modifier,
    behaviour: Modifier,
    content: @Composable RowScope.() -> Unit,
) {
    Row(
        modifier
            .fillMaxWidth()
            .clip(RowShape)
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .then(behaviour)
            .semantics(mergeDescendants = true) {}
            .heightIn(min = 60.dp)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
        content,
    )
}

@Composable
private fun RowScope.RowText(
    title: String,
    summary: String?,
    color: Color = LocalContentColor.current,
) {
    Column(Modifier.weight(1f)) {
        Text(title, color = color, style = MaterialTheme.typography.titleMedium)
        summary?.let {
            Text(
                it,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}
