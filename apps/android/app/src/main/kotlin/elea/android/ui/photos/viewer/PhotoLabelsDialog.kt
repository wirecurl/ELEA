package elea.android.ui.photos.viewer

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.InputChip
import androidx.compose.material3.InputChipDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.SuggestionChipDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.StarPicker
import elea.android.ui.people.plain
import elea.android.ui.photos.Labels
import elea.store.Library
import elea.store.PhotoLabels
import elea.store.isSameKeyword
import elea.store.keywordOf
import kotlinx.coroutines.launch

/** The stars and keywords of the photo with this [key], to change. Each change counts at once. */
@Composable
internal fun PhotoLabelsDialog(
    key: Long,
    current: PhotoLabels,
    library: Library,
    labels: Labels,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.info_labels)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                StarPicker(current.stars, labels) { scope.launch { library.rate(key, it) } }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    current.keywords.forEach {
                        KeywordChip(it) { scope.launch { library.label(key, it, belongs = false) } }
                    }
                }
                KeywordField(library, current.keywords) { scope.launch { library.label(key, it, belongs = true) } }
            }
        },
        confirmButton = { TextButton(onDismiss) { Text(stringResource(R.string.done)) } },
    )
}

/** Asks for a keyword beside those the photo [has], one that others have or a new one. */
@Composable
internal fun ColumnScope.KeywordField(
    library: Library,
    has: List<String>,
    onAdd: (String) -> Unit,
) {
    val used by remember(library) { library.keywords }.collectAsStateWithLifecycle(emptyList())
    val typed = rememberTextFieldState()
    val offer = offered(typed.text, used, has)
    val add = { keyword: String ->
        typed.clearText()
        onAdd(keyword)
    }
    OutlinedTextField(
        typed,
        Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.keyword_add)) },
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
        onKeyboardAction = { close -> (offer.new ?: offer.same)?.let(add) ?: close() },
        lineLimits = TextFieldLineLimits.SingleLine,
    )
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        offer.known.forEach { SuggestionChip({ add(it) }, { KeywordText(it) }) }
        offer.new?.let {
            SuggestionChip(
                { add(it) },
                { KeywordText(stringResource(R.string.keyword_create, it)) },
                icon = { EleaIcon(R.drawable.lucide_plus, null, size = SuggestionChipDefaults.IconSize) },
            )
        }
    }
}

/** What can be added after what is typed. */
internal class KeywordOffer(
    /** Some keywords of other photos, the usual ones first. */
    val known: List<String>,
    /** The one of those that was typed in full. */
    val same: String?,
    /** What was typed, where no photo has it yet. */
    val new: String?,
)

internal fun offered(
    typed: CharSequence,
    used: List<String>,
    has: List<String>,
): KeywordOffer {
    val keyword = keywordOf(typed)
    val others = used.filter { name -> has.none { isSameKeyword(it, name) } }
    val same = keyword?.let { others.firstOrNull { name -> isSameKeyword(name, it) } }
    return KeywordOffer(
        known = others.filter { plain(typed).trim() in plain(it) }.sortedBy { it != same }.take(OFFERED),
        same = same,
        new = keyword?.takeIf { same == null && has.none { name -> isSameKeyword(name, it) } },
    )
}

private const val OFFERED = 6

@Composable
private fun KeywordChip(
    keyword: String,
    onRemove: () -> Unit,
) = InputChip(
    selected = false,
    onRemove,
    { KeywordText(keyword) },
    trailingIcon = {
        val label = stringResource(R.string.keyword_remove, keyword)
        EleaIcon(R.drawable.lucide_x, label, size = InputChipDefaults.IconSize)
    },
)

@Composable
private fun KeywordText(text: String) = Text(text, maxLines = 1, overflow = TextOverflow.Ellipsis)
