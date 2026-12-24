package elea.store

import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class PlacesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
    }

    @After
    fun close() = database.close()

    private fun apply(vararg assets: String) =
        Mirror(database).apply(
            parsed(page(libraries = listOf(library(), library(SHARED, "shared")), assets = assets.toList())),
            sync = 1,
        )

    private fun places(scope: Scope = Scope.ALL) = database.scan { readPlaces(it, scope) }

    private fun counts(scope: Scope = Scope.ALL) = places(scope).map { it.place.city to it.count }

    private fun idOf(key: Long) =
        database.look { it.query("SELECT id FROM assets WHERE key = ?", key) { row -> row.getText(0) } }.single()

    @Test
    fun `the place with the most comes first, those alike by name`() {
        apply(
            asset(1, city = "Köln"),
            asset(2, city = "Aachen"),
            asset(3, city = "Bonn"),
            asset(4, city = "Bonn"),
            asset(5),
        )
        assertEquals(listOf("Bonn" to 2, "Aachen" to 1, "Köln" to 1), counts())
        val bonn = places().first()
        assertEquals(placeOf("Bonn"), bonn.id)
        assertEquals(1.0 to 2.0, bonn.latitude to bonn.longitude)
        assertEquals(Place("Bonn", null, "DE"), bonn.place)
    }

    @Test
    fun `German names are there wherever a place is named, for as long as the server has them`() {
        val german = PlaceNames("München", "Bayern")
        val munich = Place("Munich", "Region of Munich", "DE", german)
        apply(
            asset(1, city = "Munich", german = german),
            asset(2, city = "Munich", german = german),
            asset(3, city = "Bonn"),
        )
        assertEquals(listOf(munich, Place("Bonn", null, "DE")), places().map { it.place })
        val month = database.scan { readTimeline(it, TimelineView.LIBRARY) }.months.single()
        assertEquals(listOf(CityName("Munich", "München"), CityName("Bonn")), month.places)
        assertEquals(munich, database.look { readAsset(it, places().first().cover.key) }?.place)

        apply(asset(1, city = "Munich", german = german.copy(city = "Minga")))
        assertEquals(
            "Minga",
            places()
                .first()
                .place.german
                ?.city,
        )

        apply(asset(1, city = "Munich"), asset(2, city = "Munich"))
        assertEquals(listOf(null, null), places().map { it.place.german })
    }

    @Test
    fun `the newest photo is the cover`() {
        apply(
            asset(1, city = "Bonn", taken = "2024-05-01T12:00:00"),
            asset(2, city = "Bonn", taken = "2024-05-03T12:00:00", thumbhash = "AQID"),
            asset(3, city = "Bonn", taken = "2024-05-02T12:00:00"),
        )
        val cover = places().single().cover
        assertEquals(id(2), idOf(cover.key))
        assertArrayEquals(byteArrayOf(1, 2, 3), cover.thumbhash)
        assertEquals(versionOf(byteArrayOf(1, 2, 3)), cover.version)

        apply(asset(4, city = "Bonn", taken = "2024-05-04T12:00:00", thumbhash = null))
        assertNull(places().single().cover.thumbhash)
    }

    @Test
    fun `places have what the library shows, in both libraries or one`() {
        val file = "ab".repeat(32)
        apply(
            asset(1, city = "Bonn", sha256 = file),
            asset(2, city = "Bonn", sha256 = file, library = SHARED),
            asset(3, city = "Köln"),
            asset(4, city = "Aachen", archived = true),
            asset(5, city = "Aachen", trashedAt = "2024-06-02T00:00:00Z"),
        )
        assertEquals(listOf("Bonn" to 1, "Köln" to 1), counts())
        assertEquals(listOf("Bonn" to 1, "Köln" to 1), counts(Scope.PERSONAL))
        assertEquals(listOf("Bonn" to 1), counts(Scope.SHARED))
    }

    @Test
    fun `without a shared library it has no places`() {
        Mirror(database).apply(parsed(page(libraries = listOf(library()), assets = listOf(asset(1, city = "Bonn")))), 1)
        assertEquals(listOf(1, 1, 0), listOf(Scope.ALL, Scope.PERSONAL, Scope.SHARED).map { places(it).size })
    }
}
