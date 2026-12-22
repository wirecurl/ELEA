package elea.backup

import elea.core.ApiException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.net.URLDecoder

class ProtocolTest {
    @Test
    fun `file names pass a header whatever they hold`() {
        for (name in listOf("IMG_1.jpg", "Café & 50%+.jpg", "写真\n\t\"x\".heic", "🌄.mp4", "")) {
            val encoded = percentEncoded(name)
            assertTrue(encoded, encoded.all { it in '!'..'~' })
            assertEquals(name, URLDecoder.decode(encoded, "UTF-8"))
        }
    }

    @Test
    fun `only what is clear is said about the camera`() {
        assertEquals(true, cameraPhoto("DCIM/Camera/"))
        assertEquals(false, cameraPhoto("DCIM/Screenshots/"))
        assertEquals(false, cameraPhoto("Pictures/Screenshots/"))
        assertNull(cameraPhoto("Pictures/"))
        assertNull(cameraPhoto("DCIM/Expert RAW/"))
    }

    @Test
    fun `tells lasting refusals from passing ones`() {
        fun refused(
            status: Int,
            code: String = "x",
        ) = ApiException.Refused(status, code, emptyList(), null, "")

        for (status in listOf(400, 403, 404, 413, 415, 422)) assertTrue("$status", refused(status).lasting)
        for (status in listOf(401, 408, 425, 429, 500, 502, 503)) assertFalse("$status", refused(status).lasting)
        assertFalse(refused(409, "upload_superseded").lasting)
        assertFalse(refused(404, "upload_not_found").lasting)
        assertFalse(refused(400, "invalid_request").lasting)
        assertTrue(ApiException.Unexpected(413).lasting)
        assertFalse(ApiException.Unexpected(403).lasting)
        assertFalse(ApiException.Unreachable(IOException()).lasting)
    }
}
