package elea.android.ui.search

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.albums.Chips
import elea.android.ui.albums.KeywordsRow
import elea.android.ui.albums.Section
import elea.android.ui.components.Choice
import elea.android.ui.components.StarPicker
import elea.android.ui.photos.Labels
import elea.core.ApiException
import elea.store.KeywordsMatch
import elea.store.LABEL_FILTERS_SINCE
import elea.store.LabelFilter
import elea.store.Library
import elea.store.SearchQuery

/** Whether the server narrows a search by stars and keywords; one from before would refuse it. */
@Composable
internal fun canFilterLabels(library: Library): Boolean {
    LaunchedEffect(library) {
        try {
            library.serverSearching.refresh()
        } catch (_: ApiException) {
            // What it said last still holds.
        }
    }
    val level by library.serverSearching.level.collectAsStateWithLifecycle()
    return level >= LABEL_FILTERS_SINCE
}

/** Shows what has a keyword, for photos wherever they are shown; null where the server could not. */
internal val LocalFindKeyword = staticCompositionLocalOf<((String) -> Unit)?> { error("only for who is signed in") }

/** Asks which stars and keywords photos should have. Each choice counts at once. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LabelsSheet(
    filter: LabelFilter,
    library: Library,
    labels: Labels,
    onChange: (LabelFilter) -> Unit,
    onDismiss: () -> Unit,
) = ModalBottomSheet(
    onDismiss,
    sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    containerColor = MaterialTheme.colorScheme.surfaceContainer,
) {
    Column(
        // The row brings the other 16 dp of its own.
        Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 8.dp).padding(bottom = 24.dp),
        Arrangement.spacedBy(20.dp),
    ) {
        val aligned = Modifier.padding(horizontal = 16.dp)
        Text(
            stringResource(R.string.info_labels),
            aligned.semantics { heading() },
            style = MaterialTheme.typography.titleLarge,
        )
        Box(aligned) {
            Section(R.string.smart_rating) {
                StarsFilter(filter.stars, filter.unrated, canBeNone = true, labels) { stars, unrated ->
                    onChange(filter.copy(stars = stars, unrated = unrated))
                }
            }
        }
        KeywordsRow(emptySet(), library, filter.keywords, filter.match, SearchQuery.MAX_KEYWORDS, labels) {
            onChange(filter.copy(keywords = it))
        }
        if (filter.keywords.size > 1) {
            Box(aligned) { KeywordsMatchSection(filter.match) { onChange(filter.copy(match = it)) } }
        }
    }
}

/** At least so many [stars], or where that [canBeNone] those without any; a tap on what is chosen leaves both. */
@Composable
internal fun StarsFilter(
    stars: Int?,
    unrated: Boolean,
    canBeNone: Boolean,
    labels: Labels,
    onChange: (stars: Int?, unrated: Boolean) -> Unit,
) = FlowRow(
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    itemVerticalAlignment = Alignment.CenterVertically,
) {
    // Its first star, not the space to tap around it, stands in line with the rest.
    Box(Modifier.offset(x = (-12).dp)) { StarPicker(stars, labels) { onChange(it, false) } }
    if (canBeNone || unrated) {
        FilterChip(unrated, { onChange(null, !unrated) }, label = { Text(stringResource(R.string.rating_none)) })
    }
}

@Composable
internal fun KeywordsMatchSection(
    match: KeywordsMatch,
    onChoose: (KeywordsMatch) -> Unit,
) = Section(R.string.keywords_match) {
    Chips(
        listOf(
            Choice(KeywordsMatch.ALL, stringResource(R.string.keywords_all)),
            Choice(KeywordsMatch.ANY, stringResource(R.string.keywords_any)),
        ),
        match,
        onChoose,
    )
}

/** The stars that are asked for; null for any. */
@Composable
internal fun LabelFilter.starsText(labels: Labels): String? =
    if (unrated) stringResource(R.string.rating_none) else stars?.let { labels.count(R.plurals.rating_from, it) }

/** The keywords that are asked for, with an "and" or an "or", which says which of the two it is; null for any. */
@Composable
internal fun LabelFilter.keywordsText(labels: Labels): String? =
    when {
        keywords.isEmpty() -> {
            null
        }

        match == KeywordsMatch.ALL || keywords.size == 1 -> {
            labels.list(keywords)
        }

        else -> {
            stringResource(R.string.keywords_or, keywords.dropLast(1).joinToString(), keywords.last())
        }
    }
