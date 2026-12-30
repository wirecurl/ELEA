package elea.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.encodeToJsonElement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RedEyeTest {
    private fun eye(
        radius: String = "0.01",
        least: String = "1.5",
        more: String = "",
    ) = """{"at":[0.4,0.3],"radius":$radius,"least":$least$more}"""

    private fun known(vararg eyes: String) = RedEye.allKnown(Json.parseToJsonElement(eyes.contentToString()))

    @Test
    fun `eyes are read and written as the server has them`() {
        assertEquals(listOf(RedEye(Place(0.4, 0.3), radius = 0.01, least = 1.5)), known(eye()))
        assertEquals(Json.parseToJsonElement("[${eye()}]"), Json.encodeToJsonElement(known(eye())))
    }

    @Test
    fun `what a later app says of eyes makes them unknown`() {
        assertNull("a field", known(eye(), eye(more = ""","animal":true""")))
        assertNull("something else", known("1"))
        assertNull(RedEye.allKnown(Json.parseToJsonElement("{}")))
        assertNull("a wide one", known(eye(radius = "0.06")))
        assertNull("one that glows without a limit", known(eye(least = "0")))
    }

    @Test
    fun `there may be so many`() {
        assertEquals(MOST_EYES, known(*Array(MOST_EYES) { eye() })?.size)
        assertNull(known(*Array(MOST_EYES + 1) { eye() }))
    }
}
