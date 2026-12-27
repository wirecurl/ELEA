package elea.store

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** What stars and keywords leave of the library, by the cases the server is tested with. */
class LabelFilterTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var changes: Changes

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        changes = Changes(database)
    }

    @After
    fun close() = database.close()

    private fun apply(
        vararg assets: String,
        stacks: List<String> = emptyList(),
    ) = Mirror(database).apply(
        parsed(page(assets.toList(), listOf(library(), library(SHARED, "shared")), stacks = stacks)),
        changes.beginSync(),
    )

    private fun numbers(timeline: Timeline): List<Int> {
        val ids =
            database.look { it.query("SELECT key, id FROM assets") { row -> row.getLong(0) to row.getText(1) } }.toMap()
        return (0 until timeline.size).map { ids.getValue(timeline.key(it)).takeLast(4).toInt(16) }
    }

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun shown(
        labels: LabelFilter,
        archived: Boolean = false,
        scope: Scope = Scope.ALL,
    ) = numbers(
        database.scan {
            readMatching(it, SearchQuery("", scope = scope, archived = archived, subject = Subject(labels = labels)))
        },
    )

    /** See `KeywordsMatch` in `crates/protocol`. */
    @Serializable
    private class Cases(
        val assets: List<CaseAsset>,
        val stacks: List<CaseStack>,
        val shown: List<Shown>,
    )

    @Serializable
    private class CaseAsset(
        val name: String,
        val taken: String,
        val file: Int,
        val library: String = "personal",
        val by: String = "anna",
        val rating: Int? = null,
        val keywords: List<String> = emptyList(),
        val archived: Boolean = false,
        val trashed: Boolean = false,
        val stack: String? = null,
    )

    @Serializable
    private class CaseStack(
        val name: String,
        val key: String,
    )

    @Serializable
    private class Shown(
        val rating: Int? = null,
        val unrated: Boolean = false,
        val keywords: List<String> = emptyList(),
        val keywordsMatch: KeywordsMatch = KeywordsMatch.ALL,
        val scope: String = Scope.ALL.key,
        val archived: Boolean = false,
        val assets: List<String>,
    )

    @Test
    fun `they leave what they do on the server`() {
        val cases = Json.decodeFromString<Cases>(File("../../../crates/protocol/label-cases.json").readText())
        val names = cases.assets.map { it.name }
        val libraries = mapOf("personal" to PERSONAL, "shared" to SHARED)
        val members = mapOf("anna" to ME, "ben" to BEN)
        val stacks = cases.stacks.map { it.name }
        apply(
            *cases.assets
                .mapIndexed { number, asset ->
                    asset(
                        number,
                        taken = "${asset.taken}T12:00:00",
                        library = libraries.getValue(asset.library),
                        archived = asset.archived,
                        trashedAt = if (asset.trashed) "2024-06-02T00:00:00Z" else null,
                        stack = asset.stack?.let { 0x900 + stacks.indexOf(it) },
                        contributor = members.getValue(asset.by),
                        resources = listOf(resource(number + 0x1000, sha256 = "%064x".format(asset.file))),
                        rating = asset.rating,
                        keywords = asset.keywords,
                    )
                }.toTypedArray(),
            stacks = cases.stacks.mapIndexed { index, stack -> stack(0x900 + index, names.indexOf(stack.key)) },
        )

        cases.shown.forEach { case ->
            val labels = LabelFilter(case.rating, case.unrated, case.keywords, case.keywordsMatch)
            val scope = Scope.entries.single { it.key == case.scope }
            assertEquals("$labels in $scope", case.assets, shown(labels, case.archived, scope).map(names::get))
        }
    }

    @Test
    fun `what waits for the server counts as it shows here`() {
        apply(asset(1, rating = 4, keywords = listOf("Zoo")), asset(2))
        changes.rate(key(1), null)
        changes.rate(key(2), 5)
        changes.label(key(2), "Käse", belongs = true)
        assertEquals(listOf(2), shown(LabelFilter(stars = 1)))
        assertEquals(listOf(1), shown(LabelFilter(unrated = true)))
        assertEquals(listOf(2), shown(LabelFilter(keywords = listOf("KÄSE"))))
    }

    @Test
    fun `a stack opens with what fits of it`() {
        apply(
            asset(1, taken = "2024-05-01T12:00:01", stack = 0x900),
            asset(2, taken = "2024-05-01T12:00:02", stack = 0x900, keywords = listOf("Zoo")),
            asset(3, taken = "2024-05-01T12:00:03", stack = 0x900, keywords = listOf("ZOO"), rating = 2),
            stacks = listOf(stack(0x900, keyAsset = 1)),
        )
        val zoo = Subject(labels = LabelFilter(keywords = listOf("zoo")))
        val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY, Scope.ALL, zoo) }
        assertEquals(listOf(2) to 2, numbers(timeline) to timeline.photos(0))
        val stack = database.look { readStack(it, timeline.key(0), TimelineView.LIBRARY, Scope.ALL, zoo) }
        assertEquals(listOf(2, 3), stack?.let { numbers(it.photos) })
    }
}
