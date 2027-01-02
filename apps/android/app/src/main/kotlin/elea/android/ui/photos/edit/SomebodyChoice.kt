package elea.android.ui.photos.edit

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.inSightWhen
import elea.core.SubjectKind
import elea.engine.PhotoDraft

/** With the ring around it, it is as large as a finger needs. */
private val CutSize = DpSize(40.dp, 40.dp)

/** Chooses whom the improvements are for: all persons of the [photo] or one of them, each as a cut-out of it. */
@Composable
internal fun SomebodyChoice(
    improvements: Improvements,
    photo: Bitmap,
    draft: PhotoDraft,
    modifier: Modifier = Modifier,
) {
    val label = stringResource(R.string.edit_improve_whom)
    val choices = improvements.choices
    val persons =
        remember(choices, draft) {
            choices
                .mapNotNull { somebody -> somebody.person?.let { somebody to it.frameIn(draft) } }
                .sortedBy { (_, frame) -> frame.centreX }
        }
    Row(
        modifier
            .horizontalScroll(rememberScrollState())
            .padding(start = 16.dp)
            .selectableGroup()
            .semantics { contentDescription = label },
    ) {
        choices.filter { it.person == null }.forEach { all ->
            val name = stringResource(R.string.edit_improve_everyone)
            Entry(improvements, all, name) {
                Row(
                    Modifier
                        .height(CutSize.height)
                        .clip(MaterialTheme.shapes.small)
                        .background(MaterialTheme.colorScheme.surfaceContainerHighest)
                        .padding(horizontal = 10.dp),
                    Arrangement.spacedBy(6.dp),
                    Alignment.CenterVertically,
                ) {
                    EleaIcon(R.drawable.lucide_users, null, size = 18.dp)
                    Text(name, maxLines = 1, style = MaterialTheme.typography.labelLarge)
                }
            }
        }
        persons.forEachIndexed { index, (somebody, frame) ->
            val place = stringResource(frame.sideOf(draft))
            Entry(improvements, somebody, stringResource(R.string.edit_persons_name, letterOf(index), place)) {
                CutOut(photo, frame, draft, CutSize)
                PersonLetter(index, Modifier.align(Alignment.BottomStart).padding(1.dp), size = 16.dp)
            }
        }
    }
}

@Composable
private fun Entry(
    improvements: Improvements,
    somebody: Somebody,
    name: String,
    content: @Composable BoxScope.() -> Unit,
) {
    val chosen = improvements.chosen
    // The server may have found all of them anew since.
    val isChosen =
        somebody.subject == chosen || (somebody.person == null && chosen?.kind == SubjectKind.EVERYONE)
    val ring = if (isChosen) MaterialTheme.colorScheme.primary else Color.Transparent
    Box(
        Modifier
            .inSightWhen(isChosen)
            .alpha(if (somebody.isFree) 1f else 0.4f)
            .clip(MaterialTheme.shapes.medium)
            .selectable(isChosen, enabled = somebody.isFree, role = Role.RadioButton) {
                if (!isChosen) improvements.choose(somebody)
            }.semantics { contentDescription = name }
            .border(2.dp, ring, MaterialTheme.shapes.medium)
            .padding(4.dp),
        content = content,
    )
}
