package elea.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.encodeToJsonElement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RetouchSpotTest {
    private fun spot(
        radius: String = "0.01",
        pieces: Int = 1,
        more: String = "",
        within: String = "",
    ): String {
        val piece = """{"points":[[0.4,0.3]],"from":[0.05,0.0]$within}"""
        return """{"radius":$radius,"pieces":${List(pieces) { piece }}$more}"""
    }

    private fun known(spots: List<String>) = RetouchSpot.allKnown(Json.parseToJsonElement("$spots"))

    @Test
    fun `spots are read and written as the server has them`() {
        val cable =
            """{"radius":0.004,"copies":true,"pieces":[{"points":[[0.1,0.1],[0.2,0.12]],"from":[0.0,0.03]},""" +
                """{"points":[[0.2,0.12],[0.3,0.1]],"from":[0.02,-0.03]}]}"""
        val spots = listOf(spot(), cable)
        val read = checkNotNull(known(spots))
        assertEquals(listOf(false to 1, true to 2), read.map { it.copies to it.pieces.size })
        assertEquals(Place(0.02, -0.03), read[1].pieces[1].from)
        assertEquals(spots.map(Json::parseToJsonElement), read.map { Json.encodeToJsonElement(it) })
    }

    @Test
    fun `what a later app says of spots makes them unknown`() {
        assertNull("a field", known(listOf(spot(more = ""","blur":1"""))))
        assertNull("in a piece", known(listOf(spot(within = ""","turned":90"""))))
        assertNull("something else", known(listOf("1")))
        assertNull(RetouchSpot.allKnown(Json.parseToJsonElement("{}")))
        assertNull("a wide one", known(listOf(spot(radius = "0.06"))))
        assertNull("one that is nowhere", known(listOf(spot(pieces = 0))))
    }

    @Test
    fun `there may be so many`() {
        assertEquals(MOST_SPOTS, known(List(MOST_SPOTS) { spot(pieces = 2) })?.size)
        assertNull(known(List(MOST_SPOTS + 1) { spot() }))
        assertNull(known(List(MOST_SPOTS) { spot(pieces = 2) }.drop(1) + spot(pieces = 3)))
    }
}
