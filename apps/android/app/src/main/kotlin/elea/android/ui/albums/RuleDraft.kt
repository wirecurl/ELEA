package elea.android.ui.albums

import elea.store.AlbumRule
import elea.store.KeywordsMatch
import elea.store.PersonSummary
import elea.store.RuleTime
import elea.store.SearchQuery
import elea.store.SpanUnit
import elea.store.Subject
import java.time.LocalDate

internal enum class TimeMode { ANY, YEAR, DATES, LAST }

internal enum class TimeProblem { YEAR, NO_DAY, ORDER, COUNT }

/** When the photos were taken as the form has it: what was entered for one mode stays while another is chosen. */
internal data class TimeDraft(
    val mode: TimeMode,
    val year: String,
    val from: LocalDate? = null,
    val to: LocalDate? = null,
    val count: String = "12",
    val unit: SpanUnit = SpanUnit.MONTHS,
) {
    val problem: TimeProblem?
        get() =
            when (mode) {
                TimeMode.ANY -> {
                    null
                }

                TimeMode.YEAR -> {
                    TimeProblem.YEAR.takeUnless { year.toIntOrNull() in AlbumRule.YEARS }
                }

                TimeMode.DATES -> {
                    when {
                        from == null && to == null -> TimeProblem.NO_DAY
                        from != null && to != null && from > to -> TimeProblem.ORDER
                        else -> null
                    }
                }

                TimeMode.LAST -> {
                    TimeProblem.COUNT.takeUnless { count.toIntOrNull() in AlbumRule.COUNTS }
                }
            }

    /** The criterion of a draft without a [problem]; null for any time. */
    val time: RuleTime?
        get() =
            when (mode) {
                TimeMode.ANY -> null
                TimeMode.YEAR -> RuleTime.Year(year.toInt())
                TimeMode.DATES -> RuleTime.Dates(from, to)
                TimeMode.LAST -> RuleTime.Last(count.toInt(), unit)
            }

    companion object {
        fun of(
            time: RuleTime?,
            today: LocalDate,
        ): TimeDraft {
            val draft = TimeDraft(TimeMode.ANY, "${today.year}")
            return when (time) {
                null -> draft
                is RuleTime.Year -> draft.copy(mode = TimeMode.YEAR, year = "${time.year}")
                is RuleTime.Dates -> draft.copy(mode = TimeMode.DATES, from = time.from, to = time.to)
                is RuleTime.Last -> draft.copy(mode = TimeMode.LAST, count = "${time.count}", unit = time.unit)
            }
        }
    }
}

/**
 * What a smart album can take over of a search: its filters. Its words put photos in an order and leave none out, and no
 * album shows the archive. Null when that leaves nothing to go by; a library alone is no filter.
 */
internal fun SearchQuery.rule(): AlbumRule? {
    val isFiltered = kind != null || favourites || subject != Subject.ANY || from != null || to != null
    if (archived || !isFiltered) return null
    return AlbumRule(
        scope = scope,
        people = subject.people,
        time = if (from != null || to != null) RuleTime.Dates(from, to) else null,
        places = listOfNotNull(subject.place),
        kind = kind,
        favourites = favourites,
        collection = subject.collection,
        rating = subject.labels.stars,
        unrated = subject.labels.unrated,
        keywords = subject.labels.keywords,
        // One alone matches either way, and apps from before know only "any".
        keywordsMatch = subject.labels.match.takeIf { subject.labels.keywords.size > 1 } ?: KeywordsMatch.ANY,
    )
}

/** What someone types as a number, as far as it can be part of one. */
internal fun digits(
    typed: String,
    most: Int = 4,
): String = typed.filter { it in '0'..'9' }.take(most)

/**
 * Whom a rule can name beside those with the ids [chosen]: people with a name who are not hidden, each name once, since
 * somebody of the same name in both libraries is one person to a rule.
 */
internal fun nameable(
    people: List<PersonSummary>,
    chosen: List<String>,
    order: Comparator<in String>,
): List<PersonSummary> {
    val (kept, others) = people.partition { it.person.id in chosen }
    val names = kept.mapNotNullTo(HashSet()) { it.person.name }
    val free = others.filter { !it.person.isHidden && it.person.name?.let(names::add) == true }
    return (kept + free).sortedWith { one, other ->
        order.compare(one.person.name.orEmpty(), other.person.name.orEmpty())
    }
}
