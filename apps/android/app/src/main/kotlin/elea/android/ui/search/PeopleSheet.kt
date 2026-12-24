package elea.android.ui.search

import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoicesSheet
import elea.android.ui.components.ChoicesTexts
import elea.android.ui.people.FaceImage
import elea.android.ui.people.choices
import elea.android.ui.people.count
import elea.android.ui.photos.Labels
import elea.store.PersonSummary
import elea.store.SearchQuery

/**
 * Whom a search can ask for beside those with the ids [chosen]: people with a name who are not hidden, and once there
 * is one only those of the same library, since no photo is in both.
 */
internal fun askable(
    people: List<PersonSummary>,
    chosen: List<String>,
    order: Comparator<in String>,
): List<PersonSummary> {
    val library = people.firstOrNull { it.person.id in chosen }?.person?.isShared
    return people
        .choices(order)
        .filter { it.person.id in chosen || !it.person.isHidden }
        .filter { library == null || it.person.isShared == library }
}

/** Asks who of [people] has to be in the photos, all at once. */
@Composable
internal fun PeopleSheet(
    people: List<PersonSummary>,
    current: List<String>,
    marksShared: Boolean,
    labels: Labels,
    onChoose: (List<String>) -> Unit,
    onDismiss: () -> Unit,
) {
    val texts =
        ChoicesTexts(
            title = stringResource(R.string.search_people_title),
            about = stringResource(R.string.search_people_text),
            full = stringResource(R.string.search_people_most, labels.number(SearchQuery.MAX_PEOPLE)),
            none = stringResource(R.string.search_people_none),
            field = stringResource(R.string.person_find),
            empty = stringResource(R.string.person_none_found),
            confirm = stringResource(R.string.search_people_show),
        )
    val shared = stringResource(R.string.library_shared).takeIf { marksShared }
    val order = remember(labels) { labels.sorting() }
    val choices =
        remember(people, labels, order, shared) {
            { chosen: List<String> ->
                askable(people, chosen, order).map {
                    val library = shared.takeIf { _ -> it.person.isShared }
                    Choice(
                        it.person.id,
                        it.person.name.orEmpty(),
                        listOfNotNull(it.count(labels), library).joinToString(" · "),
                    )
                }
            }
        }
    ChoicesSheet(texts, choices, current, SearchQuery.MAX_PEOPLE, onChoose, onDismiss) { id ->
        FaceImage(people.firstOrNull { it.person.id == id }?.face, Modifier.size(44.dp))
    }
}
