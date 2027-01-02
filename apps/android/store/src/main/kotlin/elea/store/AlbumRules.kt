package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import java.time.LocalDate

/** What a smart album shows: what meets all of these. A list holds at most [MAX_ENTRIES]. */
@Serializable
public data class AlbumRule(
    @Serializable(ScopeText::class) val scope: Scope = Scope.ALL,
    /** The ids of people the photos show. */
    val people: List<String> = emptyList(),
    val peopleMatch: PeopleMatch = PeopleMatch.ALL,
    /** The ids of people they do not show, as far as anyone knows. */
    val withoutPeople: List<String> = emptyList(),
    val time: RuleTime? = null,
    /** They were taken at one of these places. */
    val places: List<Long> = emptyList(),
    val withoutPlaces: List<Long> = emptyList(),
    @Serializable(KindText::class) val kind: Kind? = null,
    val favourites: Boolean = false,
    /** They were taken with one of these. */
    val cameras: List<RuleCamera> = emptyList(),
    /** The ids of users, one of whom added them to the library. */
    val contributors: List<String> = emptyList(),
    /** The ids of albums filled by hand, one of which they are in. */
    val albums: List<String> = emptyList(),
    /** They are in this collection, as the owner of the album has it. */
    @Serializable(CollectionText::class) val collection: PhotoCollection? = null,
    /** They have at least so many stars. */
    val rating: Int? = null,
    /** They have no stars, which leaves [rating] null. */
    val unrated: Boolean = false,
    /** They have these keywords. */
    val keywords: List<String> = emptyList(),
    val keywordsMatch: KeywordsMatch = KeywordsMatch.ANY,
) {
    public companion object {
        public const val MAX_ENTRIES: Int = 10

        /** The years a rule can name. */
        public val YEARS: IntRange = 1800..9998

        /** How many days or months it can go back. */
        public val COUNTS: IntRange = 1..1000
    }
}

/** How many of its people a rule wants to see in a photo. */
@Serializable
public enum class PeopleMatch {
    @SerialName("all")
    ALL,

    @SerialName("any")
    ANY,
}

/** When photos were taken, by the day it was there. */
@Serializable
public sealed interface RuleTime {
    /** In one of [YEARS][AlbumRule.YEARS]. */
    @Serializable
    @SerialName("year")
    public data class Year(
        val year: Int,
    ) : RuleTime

    /** From the first to the last day, one of which may be missing. */
    @Serializable
    @SerialName("dates")
    public data class Dates(
        @Serializable(DayText::class) val from: LocalDate? = null,
        @Serializable(DayText::class) val to: LocalDate? = null,
    ) : RuleTime

    /** Since so many days or months ago, [COUNTS][AlbumRule.COUNTS] of them. */
    @Serializable
    @SerialName("last")
    public data class Last(
        val count: Int,
        val unit: SpanUnit,
    ) : RuleTime
}

@Serializable
public enum class SpanUnit {
    @SerialName("days")
    DAYS,

    @SerialName("months")
    MONTHS,
}

/** A camera as its files name it. */
@Serializable
public data class RuleCamera(
    val make: String? = null,
    val model: String,
)

/** The parts of an [AlbumRule] that can be changed on their own. */
public enum class Criterion(
    /** As the server calls what belongs to it. */
    internal vararg val keys: String,
) {
    SCOPE("scope"),
    PEOPLE("people", "peopleMatch"),
    WITHOUT_PEOPLE("withoutPeople"),
    TIME("time"),
    PLACES("places"),
    WITHOUT_PLACES("withoutPlaces"),
    KIND("kind"),
    FAVOURITES("favourites"),
    CAMERAS("cameras"),
    CONTRIBUTORS("contributors"),
    ALBUMS("albums"),
    COLLECTION("collection"),
    RATING("rating", "unrated"),
    KEYWORDS("keywords", "keywordsMatch"),
}

/** The criteria of a smart album as the server has them, also those this app does not know, which stay as they are. */
public class AlbumCriteria private constructor(
    /** What the server is told and what it told. */
    internal val json: JsonObject,
    /** As far as this app can read them, without what is gone. */
    public val rule: AlbumRule,
    /** Whether they named somebody or something that is gone, or that the user does not see any more. */
    public val lacksSomething: Boolean,
) {
    /** Those that say something this app cannot read; the [rule] has nothing of them. */
    public val unreadable: Set<Criterion> =
        Criterion.entries.filterTo(HashSet()) { it.keys.any { key -> json[key]?.let { reads(key, it) } == false } }

    /** Whether there are any this app has never heard of. */
    public val hasUnknown: Boolean = json.any { (key, value) -> key !in KNOWN && key != VERSION && value.saysSomething }

    /** Whether they are in a form that came after this app, which must not touch them. */
    public val isNewer: Boolean = (json[VERSION] as? JsonPrimitive)?.intOrNull !in FIRST..LATEST

    /** Whether there is any; an album without one cannot be. */
    public val isSet: Boolean
        get() =
            rule.copy(peopleMatch = PeopleMatch.ALL, keywordsMatch = KeywordsMatch.ANY) != AlbumRule() ||
                unreadable.isNotEmpty() || hasUnknown

    /** The same with another [rule]. */
    public fun with(rule: AlbumRule): AlbumCriteria {
        val before = written(this.rule)
        val changed = written(rule).filter { (key, value) -> value != before[key] }
        val all = json + changed
        val isVersioned = changed.keys.any(SINCE::containsKey)
        return AlbumCriteria(JsonObject(if (isVersioned) versioned(all) else all), rule, lacksSomething)
    }

    override fun equals(other: Any?): Boolean = other is AlbumCriteria && other.json == json

    override fun hashCode(): Int = json.hashCode()

    public companion object {
        private const val VERSION = "version"

        /** The version of the rules with nothing that came since, so that every app and server reads them. */
        private const val FIRST = 1

        /** The versions that the later criteria came with. */
        private val SINCE =
            mapOf("collection" to 2, "rating" to 3, "keywords" to 3, "unrated" to 4, "keywordsMatch" to 4)

        /** How keywords matched before there was a choice, which a rule need not say. */
        private val ANY_KEYWORD = "keywordsMatch" to JsonPrimitive("any")

        private val LATEST = SINCE.values.max()

        /** Refuses what it does not know, so that nothing is lost unnoticed. */
        private val format = Json { encodeDefaults = true }

        private val KNOWN = written(AlbumRule()).keys

        /** Where a new album begins. */
        public val NONE: AlbumCriteria =
            AlbumCriteria(JsonObject(versioned(written(AlbumRule()))), AlbumRule(), lacksSomething = false)

        /** The [rule] the server told, without what is [gone]. */
        internal fun of(
            rule: JsonObject,
            gone: RuleGone = RuleGone(),
        ): AlbumCriteria {
            val readable = rule.filter { (key, value) -> key in KNOWN && reads(key, value) }
            val told = format.decodeFromJsonElement<AlbumRule>(JsonObject(readable))
            val left =
                told.copy(
                    people = told.people - gone.people,
                    withoutPeople = told.withoutPeople - gone.people,
                    places = told.places - gone.places,
                    withoutPlaces = told.withoutPlaces - gone.places,
                    albums = told.albums - gone.albums,
                )
            return AlbumCriteria(rule, told, lacksSomething = gone != RuleGone()).with(left)
        }

        /** The [criteria] in the version they need, without the later ones that say nothing, which it may not know. */
        private fun versioned(criteria: Map<String, JsonElement>): Map<String, JsonElement> {
            val said =
                criteria.filter { (key, value) ->
                    key !in SINCE || (value.saysSomething && key to value != ANY_KEYWORD)
                }
            return said + (VERSION to JsonPrimitive(said.keys.maxOf { SINCE[it] ?: FIRST }))
        }

        private fun written(rule: AlbumRule) = format.encodeToJsonElement(rule).jsonObject

        private fun reads(
            key: String,
            value: JsonElement,
        ): Boolean =
            try {
                val _ = format.decodeFromJsonElement<AlbumRule>(JsonObject(mapOf(key to value)))
                true
            } catch (_: SerializationException) {
                false
            }

        /** Whether the value of a criterion is another than one that is not set has. */
        private val JsonElement.saysSomething: Boolean
            get() =
                when (this) {
                    JsonNull -> false
                    is JsonPrimitive -> this != JsonPrimitive(false)
                    is JsonArray -> isNotEmpty()
                    is JsonObject -> isNotEmpty()
                }
    }
}

/** What a smart album names that is gone. */
@Serializable
internal data class RuleGone(
    val people: Set<String> = emptySet(),
    val places: Set<Long> = emptySet(),
    val albums: Set<String> = emptySet(),
)

/** What a smart album would show now. */
public data class AlbumPreview(
    val count: Int,
    /** The newest of them, as far as they are on the phone already. */
    val covers: List<Cover>,
)

/**
 * The criteria of the user's smart albums. Only the server knows what meets them, so all of it needs a connection and
 * fails with an [ApiException] without one.
 */
public class AlbumRules internal constructor(
    private val api: ApiClient,
    private val requests: Requests,
    private val database: Database,
    /** Has the server do a command after those that wait for it, and brings what came of it. */
    private val command: suspend (JsonObject) -> Unit,
) {
    public suspend fun of(album: String): AlbumCriteria =
        requests.answered { api.get<Answer>("api/albums/$album/criteria") }.let { AlbumCriteria.of(it.rule, it.gone) }

    /** The cameras of the user's photos, the one with the most first. */
    public suspend fun cameras(): List<RuleCamera> =
        requests.answered { api.get<List<CameraAnswer>>("api/cameras", mapOf("scope" to Scope.ALL.key)) }.map {
            it.camera
        }

    /** What an album with these [criteria] would show; nothing is kept of it. */
    public suspend fun preview(criteria: AlbumCriteria): AlbumPreview {
        val request = buildJsonObject { put("rule", criteria.json) }
        val answer =
            requests.answered { api.send<JsonObject, PreviewAnswer>("POST", "api/albums/preview", request) }
        val covers =
            withContext(Dispatchers.IO) { database.look { readCovers(it, answer.assets.map(PreviewAnswer.Asset::id)) } }
        return AlbumPreview(answer.assetCount, covers)
    }

    /** Makes an album with these [criteria] and answers with its id. */
    public suspend fun create(
        name: String,
        criteria: AlbumCriteria,
    ): String {
        val album = newId()
        command(
            buildJsonObject {
                put("type", "createSmartAlbum")
                put("albumId", album)
                put("name", name)
                put("rule", criteria.json)
            },
        )
        return album
    }

    /** Gives the [album] these [criteria]. When others see it, the user has to have accepted what they see then. */
    public suspend fun set(
        album: String,
        criteria: AlbumCriteria,
        acceptsFuturePhotos: Boolean = false,
    ): Unit =
        command(
            buildJsonObject {
                put("type", "setAlbumRule")
                put("albumId", album)
                put("rule", criteria.json)
                put("acceptsFuturePhotos", acceptsFuturePhotos)
            },
        )

    @Serializable
    private class Answer(
        val rule: JsonObject,
        val gone: RuleGone,
    )

    @Serializable
    private class CameraAnswer(
        val camera: RuleCamera,
    )

    @Serializable
    private class PreviewAnswer(
        val assetCount: Int,
        val assets: List<Asset>,
    ) {
        @Serializable
        class Asset(
            val id: String,
        )
    }
}

/** What stands for the assets with these [ids], as far as the store has them. */
private fun readCovers(
    connection: SQLiteConnection,
    ids: List<String>,
): List<Cover> =
    ids.flatMap { id ->
        connection.query("SELECT key, thumbhash FROM assets WHERE id = ?", id) {
            Cover(it.getLong(0), if (it.isNull(1)) null else it.getBlob(1))
        }
    }
