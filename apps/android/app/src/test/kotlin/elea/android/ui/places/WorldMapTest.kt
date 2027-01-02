package elea.android.ui.places

import androidx.compose.ui.geometry.Offset
import elea.store.Cover
import elea.store.Place
import elea.store.PlaceSummary
import elea.store.Tile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

internal fun placeAt(
    id: Long,
    latitude: Double,
    longitude: Double,
    count: Int = 1,
    country: String = "DE",
) = PlaceSummary(id, Place("City $id", null, country), latitude, longitude, count, Cover(id, null))

class WorldMapTest {
    private val frame = MapFrame(400, 600, 1f)
    private val suva = worldPoint(-18.14, 178.44)
    private val apia = worldPoint(-13.83, -171.76)

    private fun assertAt(
        expected: Offset,
        actual: Offset,
    ) = assertTrue("$actual instead of $expected", (expected - actual).getDistance() < 0.5f)

    private fun MapFrame.shows(
        view: MapView,
        point: WorldPoint,
    ) = place(view, point).let { it.x >= 0 && it.y >= 0 && it.x <= width && it.y <= height }

    @Test
    fun `projects as the tiles are drawn`() {
        assertEquals(WorldPoint(0.5, 0.5), worldPoint(0.0, 0.0))
        // Munich lies in the tile 8/136/88.
        val munich = worldPoint(48.137, 11.575)
        assertEquals(136 to 88, (munich.x * 256).toInt() to (munich.y * 256).toInt())
    }

    @Test
    fun `a point on the screen leads back to where it is`() {
        val view = frame.clamped(MapView(suva, 6.0))
        for ((latitude, longitude) in listOf(-18.14 to 178.44, -13.83 to -171.76, 48.137154 to 11.576124, 0.0 to 0.0)) {
            val point = worldPoint(latitude, longitude)
            assertEquals(latitude, point.coordinates().latitude, 1e-6)
            assertEquals(longitude, point.coordinates().longitude, 1e-6)
            val again = frame.pointAt(view, frame.place(view, point))
            // The screen is measured in single precision.
            assertEquals(point.x, again.x, 1e-6)
            assertEquals(point.y, again.y, 1e-6)
        }
    }

    @Test
    fun `what is beyond the edges of the map is still in the world`() {
        val whole = MapView(WorldPoint(0.5, 0.5), 0.0)
        val corner = MapFrame(600, 600, 1f).pointAt(whole, Offset(600f, 0f)).coordinates()
        assertEquals(85.0511, corner.latitude, 1e-4)
        assertEquals((300.0 / 256 + 0.5 - 1) * 360 - 180, corner.longitude, 1e-4)
        assertEquals(-85.0511, MapFrame(600, 600, 1f).pointAt(whole, Offset(0f, 600f)).coordinates().latitude, 1e-4)
        assertEquals("the date line has one name", -180.0, WorldPoint(1.0, 0.5).coordinates().longitude, 0.0)
    }

    @Test
    fun `the poles are the edges of the map`() {
        assertEquals(0.0, worldPoint(90.0, 0.0).y, 1e-6)
        assertEquals(1.0, worldPoint(-90.0, 0.0).y, 1e-6)
        val polar = frame.pan(MapView(WorldPoint(0.5, 0.5), 3.0), Offset(0f, 1e6f))
        assertEquals(0.0, frame.tiles(polar).minOf { it.top }.toDouble(), 0.0)
        assertTrue(frame.tiles(polar).any { it.tile.y == 0 })
        val southern = frame.pan(polar, Offset(0f, -1e6f))
        assertEquals(600, frame.tiles(southern).maxOf { it.bottom })
        assertEquals(7, frame.tiles(southern).maxOf { it.tile.y })
    }

    @Test
    fun `goes around the world across the date line`() {
        val view = MapView(WorldPoint(0.99, 0.5), 4.0)
        val on = frame.pan(view, Offset(-100f, 0f))
        assertEquals(0.99 + 100.0 / 4096 - 1, on.centre.x, 1e-9)
        assertAt(Offset(200f - 100f, 300f), frame.place(on, WorldPoint(0.99, 0.5)))
        val columns = frame.tiles(on).map { it.tile.x }.toSet()
        assertTrue(columns.containsAll(setOf(15, 0)))
    }

    @Test
    fun `tiles cover the screen without gaps at any zoom`() {
        for (density in listOf(1f, 2.625f)) {
            val frame = MapFrame(1080, 1700, density)
            for (zoom in listOf(2.8, 3.0, 5.49, 5.51, 11.77, 19.0)) {
                val view = frame.clamped(MapView(WorldPoint(0.0003, 0.41), zoom))
                val tiles = frame.tiles(view)
                assertTrue(tiles.minOf { it.left } <= 0 && tiles.maxOf { it.right } >= frame.width)
                assertTrue(tiles.minOf { it.top } <= 0 && tiles.maxOf { it.bottom } >= frame.height)
                val rows = tiles.groupBy { it.top }.values
                for (row in rows) {
                    for ((a, b) in row.sortedBy { it.left }.zipWithNext()) assertEquals(a.right, b.left)
                }
                assertTrue(tiles.all { it.tile.z <= Tile.MAX_ZOOM })
            }
        }
    }

    @Test
    fun `tiles in the middle come first`() {
        val tiles = frame.tiles(MapView(WorldPoint(0.51, 0.51), 6.0))
        val first = tiles.first()
        assertTrue(first.left <= 200 && first.right >= 200 && first.top <= 300 && first.bottom >= 300)
    }

    @Test
    fun `without room there are no tiles`() {
        assertEquals(emptyList<PlacedTile>(), MapFrame(0, 0, 1f).let { it.tiles(it.fit(listOf(suva), 56f)) })
    }

    @Test
    fun `zooming holds the point below the fingers`() {
        val view = MapView(WorldPoint(0.4, 0.4), 6.0)
        val point = WorldPoint(0.41, 0.395)
        val at = frame.place(view, point)
        assertAt(at, frame.place(frame.zoomTo(view, 8.5, at), point))
    }

    @Test
    fun `zooms no further than there are tiles and no wider than the world`() {
        val view = MapView(WorldPoint(0.5, 0.5), 3.0)
        assertEquals(19.0, frame.zoomTo(view, 25.0).zoom, 0.0)
        val world = frame.zoomTo(view, -4.0)
        assertEquals(400.0, frame.world(world.zoom), 1e-6)
        assertEquals(0.5, world.centre.y, 0.0)
    }

    @Test
    fun `fits all places with room around them`() {
        val points = listOf(worldPoint(52.5, 13.4), worldPoint(41.9, 12.5), worldPoint(48.85, 2.35))
        val view = frame.fit(points, 56f)
        points.map { frame.place(view, it) }.forEach {
            assertTrue(it.x in 55.5f..344.5f && it.y in 55.5f..544.5f)
        }
    }

    @Test
    fun `fits places on both sides of the date line the short way`() {
        val view = frame.fit(listOf(suva, apia), 56f)
        assertTrue(view.zoom > 4)
        assertTrue(frame.shows(view, suva) && frame.shows(view, apia))
        assertTrue(frame.place(view, suva).x < frame.place(view, apia).x)
    }

    @Test
    fun `a single place is shown as wide as a city, and none as the world`() {
        assertEquals(12.0, frame.fit(listOf(suva), 56f).zoom, 0.0)
        assertEquals(12.0, frame.fit(listOf(suva, suva), 56f).zoom, 0.0)
        assertEquals(frame.minZoom, frame.fit(emptyList(), 56f).zoom, 0.0)
    }

    @Test
    fun `goes the short way and holds what both views have in common`() {
        val from = MapView(WorldPoint(0.98, 0.4), 5.0)
        val to = MapView(WorldPoint(0.02, 0.4), 5.0)
        val middle = frame.between(from, to, 0.5)
        assertTrue(minOf(middle.centre.x, 1 - middle.centre.x) < 1e-9)
        assertEquals(to.centre.x, frame.between(from, to, 1.0).centre.x, 1e-9)

        val point = Offset(120f, 80f)
        val close = frame.zoomTo(from, 9.0, point)
        val held = WorldPoint(from.centre.x + (120 - 200) / frame.world(5.0), 0.4 + (80 - 300) / frame.world(5.0))
        listOf(0.0, 0.3, 0.8, 1.0).forEach { assertAt(point, frame.place(frame.between(from, close, it), held)) }
    }

    @Test
    fun `places share a marker while theirs would overlap`() {
        // At level 0 a degree is 256 / 360 dp wide.
        val near = 63.0 / 256 * 360
        val far = 65.0 / 256 * 360
        assertEquals(1, clusterPlaces(listOf(placeAt(1, 0.0, 0.0), placeAt(2, 0.0, near)), 0, 64f).size)
        assertEquals(2, clusterPlaces(listOf(placeAt(1, 0.0, 0.0), placeAt(2, 0.0, far)), 0, 64f).size)
        assertEquals(2, clusterPlaces(listOf(placeAt(1, 0.0, 0.0), placeAt(2, 0.0, near)), 1, 64f).size)
    }

    @Test
    fun `the most photographed place leads its marker, also across the date line`() {
        val places = listOf(placeAt(1, -18.14, 178.44, count = 2), placeAt(2, -13.83, -171.76, count = 5))
        val cluster = clusterPlaces(places, 2, 64f).single()
        assertEquals(listOf(2L, 1L), cluster.places.map { it.id })
        assertEquals(7, cluster.count)
        assertEquals(places[1].point, cluster.point)
        assertEquals(2, clusterPlaces(places, 5, 64f).size)
    }

    @Test
    fun `places at the poles have a marker on the map`() {
        val view = frame.fit(listOf(worldPoint(89.9, 10.0), worldPoint(78.22, 15.6)), 56f)
        assertTrue(abs(frame.place(view, worldPoint(89.9, 10.0)).y) < 600)
        assertEquals(1, clusterPlaces(listOf(placeAt(1, 90.0, 10.0), placeAt(2, 88.0, 10.0)), 3, 64f).size)
    }
}
