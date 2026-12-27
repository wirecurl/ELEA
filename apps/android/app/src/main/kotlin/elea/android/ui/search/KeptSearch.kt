package elea.android.ui.search

import elea.store.KeywordsMatch
import elea.store.Kind
import elea.store.LabelFilter
import elea.store.PhotoCollection
import elea.store.Scope
import elea.store.SearchQuery
import elea.store.Subject
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import java.time.LocalDate

/** A search in what Android keeps while the app is gone, and also while another version of it is installed. */
@Serializable
internal data class KeptSearch(
    val user: String,
    /** How many of the results were looked at. */
    val wanted: Int,
    val text: String,
    val scope: Scope = Scope.ALL,
    val kind: Kind? = null,
    val favourites: Boolean = false,
    val archived: Boolean = false,
    val place: Long? = null,
    val people: List<String> = emptyList(),
    val collection: PhotoCollection? = null,
    val stars: Int? = null,
    val unrated: Boolean = false,
    val keywords: List<String> = emptyList(),
    val match: KeywordsMatch = KeywordsMatch.ALL,
    /** The first and the last day, since 1970. */
    val from: Long? = null,
    val to: Long? = null,
) {
    constructor(user: String, wanted: Int, query: SearchQuery) : this(
        user,
        wanted,
        query.text,
        query.scope,
        query.kind,
        query.favourites,
        query.archived,
        query.subject.place,
        query.subject.people,
        query.subject.collection,
        query.subject.labels.stars,
        query.subject.labels.unrated,
        query.subject.labels.keywords,
        query.subject.labels.match,
        query.from?.toEpochDay(),
        query.to?.toEpochDay(),
    )

    val query: SearchQuery
        get() =
            SearchQuery(
                text,
                scope,
                kind,
                favourites,
                archived,
                Subject(place, people, collection, labels = LabelFilter(stars, unrated, keywords, match)),
                from?.let(LocalDate::ofEpochDay),
                to?.let(LocalDate::ofEpochDay),
            )

    fun save(): String = Json.encodeToString(this)

    companion object {
        /** Null for what another version kept that this one cannot read, or could only without one of its filters. */
        fun of(saved: Any): KeptSearch? =
            try {
                (saved as? String)?.let { Json.decodeFromString<KeptSearch>(it) }
            } catch (_: SerializationException) {
                null
            }
    }
}
