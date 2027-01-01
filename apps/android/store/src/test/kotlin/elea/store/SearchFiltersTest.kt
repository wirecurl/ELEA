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
import java.time.LocalDate

/** What the filters of a search leave of the library, by the cases the server is tested with. */
class SearchFiltersTest {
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

    @Serializable
    private class Cases(
        val people: List<CasePerson>,
        val assets: List<CaseAsset>,
        val stacks: List<CaseStack>,
        val shown: List<Shown>,
    )

    @Serializable
    private class CasePerson(
        val name: String,
        val library: String,
    )

    @Serializable
    private class CaseAsset(
        val name: String,
        val taken: String? = null,
        val offset: Int? = null,
        val arrived: String = "2024-06-01T00:00:00Z",
        val file: Int,
        val library: String = "personal",
        val by: String = "anna",
        val kind: String = "image",
        val place: String? = null,
        val people: List<String> = emptyList(),
        val favourite: Boolean = false,
        val archived: Boolean = false,
        val trashed: Boolean = false,
        val hidden: Boolean = false,
        val stack: String? = null,
    )

    @Serializable
    private class CaseStack(
        val name: String,
        val key: String,
    )

    @Serializable
    private class Shown(
        val assets: List<String>,
        val scope: String = Scope.ALL.key,
        val archived: Boolean = false,
        val favourites: Boolean = false,
        val kind: String? = null,
        val place: String? = null,
        val people: List<String> = emptyList(),
        val from: String? = null,
        val to: String? = null,
    )

    private fun names(
        timeline: Timeline,
        assets: List<CaseAsset>,
    ): List<String> {
        val ids =
            database.look { it.query("SELECT key, id FROM assets") { row -> row.getLong(0) to row.getText(1) } }.toMap()
        return (0 until timeline.size).map { assets[ids.getValue(timeline.key(it)).takeLast(4).toInt(16)].name }
    }

    @Test
    fun `they leave what they do on the server`() {
        val cases = Json.decodeFromString<Cases>(File("../../../crates/protocol/search-cases.json").readText())
        val libraries = mapOf("personal" to PERSONAL, "shared" to SHARED)
        val stacks = cases.stacks.map { it.name }
        val people = cases.people.mapIndexed { index, person -> person.name to 0x800 + index }.toMap()
        // The sync brings nothing of the libraries of others.
        val assets = cases.assets.filter { it.library == "shared" || it.by == "anna" }
        val faces = assets.flatMapIndexed { number, asset -> asset.people.map { number to people.getValue(it) } }
        val page =
            page(
                assets.mapIndexed { number, asset ->
                    asset(
                        number,
                        taken = asset.taken,
                        offsetSeconds = asset.offset,
                        createdAt = asset.arrived,
                        sha256 = "%064x".format(asset.file),
                        library = libraries.getValue(asset.library),
                        contributor = if (asset.by == "ben") BEN else ME,
                        kind = asset.kind,
                        city = asset.place,
                        favourite = asset.favourite,
                        archived = asset.archived,
                        trashedAt = if (asset.trashed) "2024-06-02T00:00:00Z" else null,
                        stack = asset.stack?.let { 0x900 + stacks.indexOf(it) },
                    )
                },
                listOf(library(), library(SHARED, "shared")),
                stacks =
                    cases.stacks.mapIndexed { index, stack ->
                        stack(0x900 + index, assets.indexOfFirst { it.name == stack.key })
                    },
                people =
                    cases.people.map {
                        person(people.getValue(it.name), it.name, libraries.getValue(it.library))
                    },
                faces = faces.mapIndexed { index, (asset, person) -> face(0xa00 + index, asset, person) },
            )
        Mirror(database).apply(parsed(page), changes.beginSync())
        val hidden = assets.indices.filter { assets[it].hidden }.map { """{"kind":"asset","id":"${id(it)}"}""" }
        Mirror(database).apply(parsed(page(tombstones = hidden)), changes.beginSync())

        cases.shown.forEach { case ->
            val query =
                SearchQuery(
                    "",
                    scope = Scope.entries.single { it.key == case.scope },
                    kind = case.kind?.let { key -> Kind.entries.single { it.key == key } },
                    favourites = case.favourites,
                    archived = case.archived,
                    subject = Subject(case.place?.let(::placeOf), case.people.map { id(people.getValue(it)) }),
                    from = case.from?.let(LocalDate::parse),
                    to = case.to?.let(LocalDate::parse),
                )
            assertEquals("$query", case.assets, names(database.scan { readMatching(it, query) }, assets))
        }
    }
}
