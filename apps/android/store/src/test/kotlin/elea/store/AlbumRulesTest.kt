package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.LocalDate
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

private const val FULL =
    """
    {"version":1,"scope":"shared","people":["p1","p2"],"peopleMatch":"any","withoutPeople":["p3"],
     "time":{"type":"dates","from":"2024-05-01","to":null},"places":[1,2],"withoutPlaces":[3],"kind":"video",
     "favourites":true,"cameras":[{"make":"Canon","model":"R5"},{"make":null,"model":"X100"}],
     "contributors":["u1"],"albums":["a1","a2"]}
    """

private fun json(text: String): JsonObject = Json.parseToJsonElement(text).jsonObject

/** A rule of the server with these keys instead of its own. */
private fun rule(changes: String): JsonObject = JsonObject(json(FULL) + json(changes))

class AlbumCriteriaTest {
    @Test
    fun `reads everything a rule can say`() {
        val criteria = AlbumCriteria.of(json(FULL))
        assertEquals(
            AlbumRule(
                scope = Scope.SHARED,
                people = listOf("p1", "p2"),
                peopleMatch = PeopleMatch.ANY,
                withoutPeople = listOf("p3"),
                time = RuleTime.Dates(LocalDate.of(2024, 5, 1), null),
                places = listOf(1, 2),
                withoutPlaces = listOf(3),
                kind = Kind.VIDEO,
                favourites = true,
                cameras = listOf(RuleCamera("Canon", "R5"), RuleCamera(null, "X100")),
                contributors = listOf("u1"),
                albums = listOf("a1", "a2"),
            ),
            criteria.rule,
        )
        assertEquals(emptySet<Criterion>(), criteria.unreadable)
        assertTrue(criteria.isSet)
        assertFalse(criteria.hasUnknown || criteria.isNewer || criteria.lacksSomething)
    }

    @Test
    fun `every key of a rule belongs to a criterion, and the other way round`() {
        assertEquals(
            AlbumCriteria.NONE.json.keys - "version" +
                setOf("collection", "rating", "keywords", "unrated", "keywordsMatch"),
            Criterion.entries.flatMap { it.keys.toList() }.toSet(),
        )
    }

    @Test
    fun `writes what was changed as the server reads it`() {
        fun written(rule: AlbumRule) =
            AlbumCriteria.NONE.with(rule).json -
                AlbumCriteria.NONE.json.keys
                    .filter {
                        AlbumCriteria.NONE.with(rule).json[it] == AlbumCriteria.NONE.json[it]
                    }.toSet()

        assertEquals(json("""{"time":{"type":"year","year":2019}}"""), written(AlbumRule(time = RuleTime.Year(2019))))
        assertEquals(
            json("""{"time":{"type":"last","count":6,"unit":"months"}}"""),
            written(AlbumRule(time = RuleTime.Last(6, SpanUnit.MONTHS))),
        )
        assertEquals(
            json("""{"time":{"type":"dates","from":null,"to":"2020-01-31"}}"""),
            written(AlbumRule(time = RuleTime.Dates(to = LocalDate.of(2020, 1, 31)))),
        )
        assertEquals(
            json("""{"scope":"personal","kind":"image","cameras":[{"make":null,"model":"X100"}]}"""),
            written(
                AlbumRule(scope = Scope.PERSONAL, kind = Kind.IMAGE, cameras = listOf(RuleCamera(model = "X100"))),
            ),
        )
        assertEquals(json("""{}"""), written(AlbumRule()))
    }

    @Test
    fun `keeps what it does not know and what it cannot read`() {
        val told =
            rule(
                """
                {"weather":{"type":"rain"},"time":{"type":"season","season":"summer"},"kind":"hologram",
                 "cameras":[{"make":"Canon","model":"R5","serial":"7"}]}
                """,
            )
        val criteria = AlbumCriteria.of(told)
        assertEquals(setOf(Criterion.TIME, Criterion.KIND, Criterion.CAMERAS), criteria.unreadable)
        assertTrue(criteria.hasUnknown)
        assertEquals("nothing changed", told, criteria.with(criteria.rule).json)

        val changed = criteria.with(criteria.rule.copy(favourites = false, places = listOf(9)))
        assertEquals(JsonObject(told + json("""{"favourites":false,"places":[9]}""")), changed.json)
        assertEquals("they still count", setOf(Criterion.TIME, Criterion.KIND, Criterion.CAMERAS), changed.unreadable)
    }

    @Test
    fun `a match of people it does not know keeps the people from being changed`() {
        assertEquals(setOf(Criterion.PEOPLE), AlbumCriteria.of(rule("""{"peopleMatch":"none"}""")).unreadable)
    }

    @Test
    fun `an unknown criterion that is not set is nothing to talk about, but is kept`() {
        val told = rule("""{"weather":null,"scenes":[],"screenshots":false,"light":{}}""")
        val criteria = AlbumCriteria.of(told)
        assertFalse(criteria.hasUnknown)
        assertEquals(told, criteria.json)
        assertTrue(AlbumCriteria.of(rule("""{"screenshots":true}""")).hasUnknown)
        assertTrue(AlbumCriteria.of(rule("""{"stars":3}""")).hasUnknown)
    }

    @Test
    fun `takes out what is gone, and only that`() {
        val gone = RuleGone(people = setOf("p2", "p3"), places = setOf(1L), albums = setOf("a1"))
        val criteria = AlbumCriteria.of(json(FULL), gone)
        assertTrue(criteria.lacksSomething)
        assertEquals(
            rule("""{"people":["p1"],"withoutPeople":[],"places":[2],"albums":["a2"]}"""),
            criteria.json,
        )
        assertEquals(listOf("p1"), criteria.rule.people)
        assertTrue("also after a change", criteria.with(criteria.rule.copy(favourites = false)).lacksSomething)
    }

    @Test
    fun `an album needs a criterion`() {
        val none = AlbumCriteria.NONE
        assertFalse(none.isSet || none.isNewer)
        assertFalse(
            "how people match says nothing without any",
            none.with(AlbumRule(peopleMatch = PeopleMatch.ANY)).isSet,
        )
        assertTrue(none.with(AlbumRule(scope = Scope.SHARED)).isSet)
        assertTrue(none.with(AlbumRule(withoutPlaces = listOf(3))).isSet)
        assertTrue(AlbumCriteria.of(json("""{"version":1,"scope":"all","weather":"rain"}""")).isSet)
        assertTrue(AlbumCriteria.of(json("""{"version":1,"scope":"all","time":{"type":"season"}}""")).isSet)
    }

    @Test
    fun `only a rule with a collection is of the second version`() {
        val told = rule("""{"version":2,"collection":"selfies"}""")
        val criteria = AlbumCriteria.of(told)
        assertFalse(criteria.isNewer || criteria.hasUnknown)
        assertEquals(PhotoCollection.SELFIES, criteria.rule.collection)
        assertEquals("nothing changed", told, criteria.with(criteria.rule).json)
        assertEquals(json(FULL), criteria.with(criteria.rule.copy(collection = null)).json)
        assertEquals(told, AlbumCriteria.of(json(FULL)).with(criteria.rule).json)

        val none = AlbumCriteria.NONE
        assertFalse("servers from before would refuse it", "collection" in none.json)
        val raw = none.with(AlbumRule(collection = PhotoCollection.RAW))
        assertTrue(raw.isSet)
        assertEquals(JsonObject(none.json + json("""{"version":2,"collection":"raw"}""")), raw.json)
        assertEquals(none, raw.with(AlbumRule()))
    }

    @Test
    fun `a rule with stars or keywords is of the third version, and of its own again without`() {
        val told = rule("""{"version":3,"collection":"selfies","rating":4,"keywords":["Zoo","Am See"]}""")
        val criteria = AlbumCriteria.of(told)
        assertFalse(criteria.isNewer || criteria.hasUnknown)
        assertEquals(4 to listOf("Zoo", "Am See"), criteria.rule.let { it.rating to it.keywords })
        val withoutStars = criteria.with(criteria.rule.copy(rating = null))
        assertEquals(JsonObject(told - "rating"), withoutStars.json)
        val before = rule("""{"version":2,"collection":"selfies"}""")
        assertEquals(before, withoutStars.with(withoutStars.rule.copy(keywords = emptyList())).json)
        assertEquals(told, AlbumCriteria.of(before).with(criteria.rule).json)

        val none = AlbumCriteria.NONE
        assertTrue("servers from before would refuse them", none.json.keys.none { it in setOf("rating", "keywords") })
        val stars = none.with(AlbumRule(rating = 1))
        assertTrue(stars.isSet)
        assertEquals(JsonObject(none.json + json("""{"version":3,"rating":1}""")), stars.json)
        assertEquals(none, stars.with(AlbumRule()))
    }

    @Test
    fun `a rule without stars or with all of several keywords is of the fourth version`() {
        val told = rule("""{"version":4,"unrated":true,"keywords":["Zoo","Am See"],"keywordsMatch":"all"}""")
        val criteria = AlbumCriteria.of(told)
        assertFalse(criteria.isNewer || criteria.hasUnknown)
        assertEquals(true to KeywordsMatch.ALL, criteria.rule.let { it.unrated to it.keywordsMatch })
        assertEquals("nothing changed", told, criteria.with(criteria.rule).json)

        val withAny = criteria.with(criteria.rule.copy(unrated = false, keywordsMatch = KeywordsMatch.ANY))
        assertEquals(rule("""{"version":3,"keywords":["Zoo","Am See"]}"""), withAny.json)
        assertEquals(
            "said by a server, though it need not be",
            KeywordsMatch.ANY,
            AlbumCriteria.of(rule("""{"version":4,"unrated":true,"keywordsMatch":"any"}""")).rule.keywordsMatch,
        )

        val none = AlbumCriteria.NONE
        assertFalse(
            "how keywords match says nothing without any",
            none.with(AlbumRule(keywordsMatch = KeywordsMatch.ALL)).isSet,
        )
        val unrated = none.with(AlbumRule(unrated = true))
        assertTrue(unrated.isSet)
        assertEquals(JsonObject(none.json + json("""{"version":4,"unrated":true}""")), unrated.json)
        assertEquals(none, unrated.with(AlbumRule()))
        assertEquals(setOf(Criterion.KEYWORDS), AlbumCriteria.of(rule("""{"keywordsMatch":"most"}""")).unreadable)
    }

    @Test
    fun `a collection it does not know stays as it is`() {
        val told = rule("""{"version":2,"collection":"pets"}""")
        val criteria = AlbumCriteria.of(told)
        assertEquals(setOf(Criterion.COLLECTION), criteria.unreadable)
        assertTrue(criteria.isSet)
        val changed = criteria.with(criteria.rule.copy(favourites = false))
        assertEquals(JsonObject(told + json("""{"favourites":false}""")), changed.json)
    }

    @Test
    fun `a rule of another version is not for this app`() {
        assertTrue(AlbumCriteria.of(rule("""{"version":5}""")).isNewer)
        assertTrue(AlbumCriteria.of(rule("""{"version":0}""")).isNewer)
        assertTrue(AlbumCriteria.of(JsonObject(json(FULL) - "version")).isNewer)
    }
}

class AlbumRulesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()

    /** The bodies of what was sent, by `METHOD path`. */
    private val sent = CopyOnWriteArrayList<Pair<String, JsonObject>>()
    private val answers = ConcurrentHashMap<String, Pair<Int, String>>()

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val name = "${request.method} ${request.url.encodedPath}"
                    if (request.method != "GET") sent += name to json(request.body?.utf8().orEmpty())
                    val (status, body) = answers[name] ?: (404 to """{"error":"not_found","message":""}""")
                    return MockResponse
                        .Builder()
                        .code(status)
                        .body(body)
                        .build()
                }
            }
        answers["GET /api/sync"] = 200 to page(listOf(asset(1), asset(2)), listOf(library()), listOf(user()))
        answers["GET /api/albums"] = 200 to "[]"
        answers["POST /api/commands"] = 200 to "{}"
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, folder.newFolder(), ME, api, WritingPainter).use {
                withTimeout(20.seconds) { block(it) }
            }
        }

    /** The commands the server got, without their ids. */
    private fun commands() = sent.filter { it.first == "POST /api/commands" }.map { it.second.getValue("command") }

    @Test
    fun `asks for the criteria of an album and for cameras`() =
        test { library ->
            answers["GET /api/albums/${id(9)}/criteria"] =
                200 to """{"rule":$FULL,"gone":{"people":[],"places":[2],"albums":[]}}"""
            val criteria = library.albumRules.of(id(9))
            assertEquals(listOf(1L) to true, criteria.rule.places to criteria.lacksSomething)

            answers["GET /api/cameras"] =
                200 to
                """[{"camera":{"make":"Canon","model":"R5"},"assetCount":3},{"camera":{"model":"X"},"assetCount":1}]"""
            assertEquals(listOf(RuleCamera("Canon", "R5"), RuleCamera(null, "X")), library.albumRules.cameras())
        }

    @Test
    fun `shows what criteria would bring, as far as the phone has it`() =
        test { library ->
            library.refresh()
            answers["POST /api/albums/preview"] =
                200 to
                """
                {"assetCount":12,"assets":[{"id":"${id(2)}"},{"id":"${id(3)}"},{"id":"${id(1)}"}],
                 "gone":{"people":[],"places":[],"albums":[]}}
                """
            val criteria = AlbumCriteria.NONE.with(AlbumRule(favourites = true))
            val preview = library.albumRules.preview(criteria)
            val timeline = library.timeline(TimelineView.LIBRARY).first()
            assertEquals(12, preview.count)
            assertEquals(2, preview.covers.size)
            assertEquals((0..1).map(timeline::key).toSet(), preview.covers.map(Cover::key).toSet())
            assertEquals(json("""{"rule":${criteria.json}}"""), sent.single().second)
        }

    @Test
    fun `makes an album, which is there by the time it is done`() =
        test { library ->
            val criteria = AlbumCriteria.NONE.with(AlbumRule(favourites = true))
            answers["GET /api/albums"] = 200 to "[${told(9, role = "owner", smart = true)}]"
            val album = library.albumRules.create("Best", criteria)
            assertEquals(1, library.albums().first().size)
            assertEquals(
                listOf(
                    json("""{"type":"createSmartAlbum","albumId":"$album","name":"Best","rule":${criteria.json}}"""),
                ),
                commands(),
            )
        }

    @Test
    fun `changes criteria after what waits for the server, and passes on why it refuses`() =
        test { library ->
            library.refresh()
            val criteria = AlbumCriteria.of(rule("""{"weather":"rain"}"""))
            val key = library.timeline(TimelineView.LIBRARY).first().key(0)
            library.change(Change.FAVOURITE, longArrayOf(key))
            library.albumRules.set(id(9), criteria, acceptsFuturePhotos = true)
            assertEquals(
                listOf("setFavourite", "setAlbumRule"),
                commands().map { (it as JsonObject).getValue("type").toString().trim('"') },
            )
            assertEquals(
                json(
                    """{"type":"setAlbumRule","albumId":"${id(9)}","rule":${criteria.json},"acceptsFuturePhotos":true}""",
                ),
                commands().last(),
            )

            answers["POST /api/commands"] = 409 to """{"error":"future_photos_not_accepted","message":""}"""
            val refused =
                assertThrows(ApiException.Refused::class.java) {
                    runBlocking { library.albumRules.set(id(9), criteria) }
                }
            assertEquals("future_photos_not_accepted", refused.code)
        }

    @Test
    fun `without a connection nothing is made or changed`() {
        test { it.refresh() }
        server.close()
        test { library ->
            val rules = library.albumRules
            listOf<suspend () -> Unit>(
                { rules.of(id(9)) },
                { rules.cameras() },
                { rules.preview(AlbumCriteria.NONE) },
                { rules.create("Best", AlbumCriteria.NONE) },
                { rules.set(id(9), AlbumCriteria.NONE) },
            ).forEach { ask -> assertThrows(ApiException.Unreachable::class.java) { runBlocking { ask() } } }
            assertEquals(0, library.status.value.waiting)
        }
    }
}
