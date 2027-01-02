package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.announced
import elea.android.ui.photos.Labels
import elea.core.SubjectKind
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.seconds

/** Long enough to be read out, and gone before it may no longer be true. */
internal val READ_OUT = 5.seconds

internal val SubjectKind.searching: Int
    @StringRes
    get() =
        when (this) {
            SubjectKind.SUBJECT -> R.string.edit_subject_searching
            SubjectKind.SKY -> R.string.edit_sky_searching
            SubjectKind.PERSON, SubjectKind.EVERYONE -> R.string.edit_persons_searching
        }

private val SubjectKind.cancel: Int
    @StringRes
    get() =
        when (this) {
            SubjectKind.SUBJECT -> R.string.edit_subject_cancel
            SubjectKind.SKY -> R.string.edit_sky_cancel
            SubjectKind.PERSON, SubjectKind.EVERYONE -> R.string.edit_persons_cancel
        }

/**
 * That something is looked for in the photo, or why there is none. A screen reader hears that, how many
 * persons there are to choose from and what was added.
 */
@Composable
internal fun SubjectState(
    search: SubjectSearch,
    tool: MaskTool,
    labels: Labels,
) {
    val (notice, searching) = search.notice to search.searching
    LaunchedEffect(search.added) {
        delay(READ_OUT)
        search.forgetAdded()
    }
    val persons = search.choice?.persons?.size
    val told =
        when {
            searching != null -> stringResource(searching.searching)
            notice is SubjectSearch.Notice.Problem -> stringResource(notice.what.textOf(notice.wanted.finds))
            notice is SubjectSearch.Notice.NoRoom -> notice.full.told(labels)
            persons != null -> pluralStringResource(R.plurals.edit_persons_list, persons, labels.number(persons))
            else -> search.added?.let { stringResource(R.string.history_mask_added, stringResource(it.label)) }
        }
    // It stays, for only what changes in it is read out, and nothing without a height is.
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 1.dp)
            .announced()
            .semantics { told?.let { contentDescription = it } },
    ) {
        when {
            told == null -> {}

            searching != null -> {
                StateRow({ CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp) }) {
                    Column(Modifier.weight(1f).clearAndSetSemantics {}) {
                        Text(told, style = MaterialTheme.typography.bodyMedium)
                        Text(
                            stringResource(R.string.edit_subject_searching_about),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    val cancel = stringResource(searching.cancel)
                    TextButton({ search.drop() }, Modifier.semantics { contentDescription = cancel }) {
                        Text(stringResource(R.string.cancel), Modifier.clearAndSetSemantics {})
                    }
                }
            }

            notice != null -> {
                StateRow({ EleaIcon(R.drawable.lucide_info, null, size = 18.dp) }) {
                    Column(Modifier.weight(1f)) {
                        Text(told, Modifier.clearAndSetSemantics {}, style = MaterialTheme.typography.bodyMedium)
                        if (notice is SubjectSearch.Notice.Problem && notice.what.passes) {
                            TextButton({ search.retry(tool) }, contentPadding = PaddingValues(vertical = 8.dp)) {
                                Text(stringResource(R.string.try_again))
                            }
                        }
                    }
                    IconAction(R.drawable.lucide_x, stringResource(R.string.viewer_close), onClick = search::hush)
                }
            }
        }
    }
}

@Composable
private fun StateRow(
    sign: @Composable () -> Unit,
    content: @Composable RowScope.() -> Unit,
) = Row(
    Modifier.fillMaxWidth().padding(start = 24.dp, end = 12.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    sign()
    content()
}
