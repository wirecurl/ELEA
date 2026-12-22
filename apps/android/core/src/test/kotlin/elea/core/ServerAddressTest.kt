package elea.core

import elea.core.ServerAddress.Reason
import kotlinx.coroutines.runBlocking
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.InetAddress
import java.net.UnknownHostException

class ServerAddressTest {
    private fun url(input: String): String =
        when (val address = parseServerAddress(input)) {
            is ServerAddress.Valid -> address.url.toString()
            is ServerAddress.Invalid -> throw AssertionError("$input is refused: ${address.reason}")
        }

    private fun assertRefused(
        reason: Reason,
        vararg inputs: String,
    ) = inputs.forEach { assertEquals(it, ServerAddress.Invalid(reason), parseServerAddress(it)) }

    @Test
    fun `adds https and drops the API's path`() {
        assertEquals("https://photos.example.com/", url("photos.example.com"))
        assertEquals("https://photos.example.com:8470/", url("photos.example.com:8470"))
        assertEquals("https://photos.example.com/", url("https://photos.example.com/api"))
        assertEquals("https://photos.example.com/", url("https://photos.example.com/api/"))
        assertEquals("https://example.com/elea/", url(" https://example.com/elea/api/ "))
        assertEquals("https://example.com/elea/", url("HTTPS://EXAMPLE.com/elea"))
    }

    @Test
    fun `allows plain HTTP on the local network`() {
        listOf(
            "http://192.168.1.5:2283/",
            "http://10.0.0.1/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://169.254.1.1/",
            "http://127.0.0.1:8470/",
            "http://localhost:2283/",
            "http://nas/",
            "http://nas.local/",
            "http://nas.lan/",
            "http://nas.home.arpa/",
            "http://elea.localhost/",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://[fc12:3456::1]/",
            "http://[fe80::1]/",
        ).forEach { assertEquals(it, url(it)) }
        assertEquals("http://nas.local./", url("http://NAS.local."))
    }

    @Test
    fun `refuses plain HTTP to everyone else`() =
        assertRefused(
            Reason.PLAIN_HTTP,
            "http://photos.example.com",
            "http://8.8.8.8",
            "http://172.15.0.1",
            "http://172.32.0.1",
            "http://192.169.0.1",
            "http://11.0.0.1",
            "http://100.64.0.1",
            "http://[2001:db8::1]",
            "http://[fe00::1]",
            "http://local.example.com",
            "http://nas.local.example.com",
            "http://notlocal.xlan",
        )

    @Test
    fun `refuses numbers that some resolvers read as another address`() =
        assertRefused(
            Reason.MALFORMED,
            "http://134744072",
            "http://0x08080808",
            "http://010.8.8.8",
            "http://10.8.8",
            "http://8.8.8.8.8",
            "https://256.1.1.1",
        )

    @Test
    fun `refuses what cannot be a server's address`() {
        assertRefused(Reason.EMPTY, "", "   ")
        assertRefused(Reason.MALFORMED, "https://", "photos example.com", "https://photos.example.com:port", "[::1")
        assertRefused(Reason.UNSUPPORTED_SCHEME, "ftp://example.com", "file:///etc/passwd", "elea://example.com")
        assertRefused(
            Reason.CREDENTIALS,
            "https://user:secret@example.com",
            "user@example.com",
            "https://:x@example.com",
        )
        assertRefused(Reason.QUERY_OR_FRAGMENT, "https://example.com/?a=b", "https://example.com/#top", "example.com?")
    }

    @Test
    fun `knows the local network by the address a name leads to`() {
        fun local(
            url: String,
            vararg addresses: String,
        ) = runBlocking { url.toHttpUrl().isOnLocalNetwork { addresses.map(InetAddress::getByName) } }

        assertTrue(local("https://photos.example.com", "2001:db8::1", "192.168.1.5"))
        assertTrue(local("https://photos.example.com", "fd00::1"))
        assertTrue(local("https://photos.example.com", "fe80::1"))
        assertFalse(local("https://photos.example.com", "203.0.113.1", "2001:db8::1"))
        assertFalse(local("http://localhost", "127.0.0.1", "::1"))
        val nowhere = { _: String -> throw UnknownHostException() }
        assertTrue(runBlocking { "http://nas.local".toHttpUrl().isOnLocalNetwork(nowhere) })
        assertFalse(runBlocking { "https://photos.example.com".toHttpUrl().isOnLocalNetwork(nowhere) })
    }
}
