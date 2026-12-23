package elea.android.ui.people

import android.content.res.Resources
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalResources
import elea.android.R
import elea.android.ui.photos.Labels
import elea.store.Person
import elea.store.PersonSummary
import java.text.Normalizer
import java.util.Locale

/** What to call a person, also one nobody named yet. */
internal fun Person.label(resources: Resources): String = name ?: resources.getString(R.string.person_unnamed)

@Composable
internal fun Person.label(): String = label(LocalResources.current)

private val Marks = Regex("\\p{Mn}+")

/** A name without what readers overlook: case, accents and the space around it. */
internal fun plain(name: CharSequence): String =
    Normalizer
        .normalize(name, Normalizer.Form.NFD)
        .replace(Marks, "")
        .lowercase(Locale.ROOT)
        .trim()

/** Whether two names are the same to a reader. */
internal fun isSameName(
    one: CharSequence,
    other: CharSequence,
): Boolean = plain(one) == plain(other)

/** Those whose name contains what is [sought]; whoever has none is never among them. */
internal fun List<PersonSummary>.matching(sought: CharSequence): List<PersonSummary> {
    val text = plain(sought)
    return filter { summary -> summary.person.name?.let { text in plain(it) } == true }
}

/** Those who can be chosen by name, sorted by it, but for the person with the id [except]. */
internal fun List<PersonSummary>.choices(
    order: Comparator<in String>,
    except: String? = null,
): List<PersonSummary> =
    filter { it.person.name != null && it.person.id != except }
        .sortedWith { one, other -> order.compare(one.person.name, other.person.name) }

/** The people as their page lists them, each group in the order the store has them in. */
internal class PeopleGroups(
    people: List<PersonSummary>,
) {
    val hidden = people.filter { it.person.isHidden }
    val named = people.filter { !it.person.isHidden && it.person.name != null }
    val unnamed = people.filter { !it.person.isHidden && it.person.name == null }
}

/** Which of two people stays when they become one, first: the one with a name, else the one in more photos. */
internal fun keptFirst(pair: Pair<PersonSummary, PersonSummary>): Pair<PersonSummary, PersonSummary> {
    val better = compareBy<PersonSummary> { it.person.name != null }.thenBy { it.count }
    return if (better.compare(pair.second, pair.first) > 0) pair.second to pair.first else pair
}

/** How many photos show the person. */
internal fun PersonSummary.count(labels: Labels): String = labels.count(R.plurals.timeline_count, count)
