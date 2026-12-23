package elea.store

import elea.core.ApiClient
import elea.core.Me
import elea.core.SessionState
import elea.core.SignedInDevice
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

class LibrariesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val files by lazy { folder.newFolder() }
    private val cache by lazy { folder.newFolder() }
    private val url = "http://127.0.0.1:1/".toHttpUrl()
    private val session = MutableStateFlow<SessionState>(SessionState.Starting)

    private fun me(
        id: String,
        name: String = "Anna",
    ) = Me(id, username = "anna", name, isAdmin = false, personalLibraryId = id(1))

    private fun signedIn(id: String) =
        SessionState.SignedIn(ApiClient(OkHttpClient(), url, "secret"), me(id), SignedInDevice("d", "Phone"))

    private fun test(block: suspend (Libraries) -> Unit) =
        runBlocking {
            val libraries = Libraries(files, cache, WritingPainter, pause = 10.milliseconds)
            val following = launch { libraries.follow(session) }
            try {
                withTimeout(20.seconds) { block(libraries) }
            } finally {
                following.cancel()
                libraries.current.value?.close()
            }
        }

    private suspend fun Libraries.of(user: String) = current.first { it?.userId == user } ?: error("not open")

    private suspend fun Libraries.closed() = current.first { it == null }

    private fun stored() =
        listOf(files, cache).map {
            it
                .resolve("libraries")
                .list()
                .orEmpty()
                .toSet()
        }

    /** Something of a user in both places. */
    private fun leave(user: String) =
        listOf(files, cache).map { root ->
            root
                .resolve("libraries/$user")
                .apply { mkdirs() }
                .resolve("something")
                .apply { writeText("private") }
        }

    @Test
    fun `nothing happens before the session is read`() {
        leave(ME)
        test { libraries ->
            // What is stored goes on once the session is known.
            assertEquals(null, libraries.current.value)
            assertEquals(listOf(setOf(ME), setOf(ME)), stored())
            session.value = signedIn(ME)
            libraries.of(ME)
            assertEquals(listOf(setOf(ME), setOf(ME)), stored())
        }
    }

    @Test
    fun `signing out closes the library and deletes everything`() =
        test { libraries ->
            session.value = signedIn(ME)
            val library = libraries.of(ME)
            leave(ME)
            session.value = SessionState.SignedOut
            libraries.closed()
            assertThrows(CancellationException::class.java) {
                runBlocking { library.timeline(TimelineView.LIBRARY).first() }
            }
            eventually { stored().all { it.isEmpty() } }
        }

    @Test
    fun `what a sign-out left behind goes at the next start`() {
        leave(ME)
        session.value = SessionState.SignedOut
        test { eventually { stored().all { it.isEmpty() } } }
    }

    @Test
    fun `an expired sign-in closes the library but keeps what is stored`() =
        test { libraries ->
            val first = signedIn(ME)
            session.value = first
            val library = libraries.of(ME)
            val left = leave(ME)
            session.value = SessionState.Expired(url, first.me)
            libraries.closed()
            session.value = signedIn(ME)
            assertTrue(libraries.of(ME) !== library)
            assertTrue(left.all(File::exists))
        }

    @Test
    fun `someone else gets a library of their own and the other one's goes`() =
        test { libraries ->
            session.value = signedIn(ME)
            libraries.of(ME)
            leave(ME)
            session.value = signedIn(id(9))
            libraries.of(id(9))
            assertEquals(setOf(id(9)), stored().first())
            assertTrue(ME !in stored().last())
        }

    @Test
    fun `another name does not open the library again`() =
        test { libraries ->
            val state = signedIn(ME)
            session.value = state
            val library = libraries.of(ME)
            session.value = state.copy(me = me(ME, name = "Anna B."))
            delay(100)
            assertSame(library, libraries.current.value)
            assertEquals(0, library.timeline(TimelineView.LIBRARY).first().size)
        }

    @Test
    fun `a store that cannot be opened is tried again`() {
        // A file where the directory of the user goes.
        val inTheWay =
            files
                .resolve("libraries")
                .apply { mkdirs() }
                .resolve(ME)
                .apply { writeText("") }
        test { libraries ->
            session.value = signedIn(ME)
            libraries.fails.first { it }
            assertTrue(inTheWay.delete())
            assertNotNull(libraries.of(ME))
            libraries.fails.first { !it }
        }
    }

    @Test
    fun `a damaged store begins anew`() {
        val directory = files.resolve("libraries/$ME").apply { mkdirs() }
        directory.resolve("library.sqlite").writeBytes(ByteArray(8192) { 7 })
        test { libraries ->
            session.value = signedIn(ME)
            assertEquals(
                0,
                libraries
                    .of(ME)
                    .timeline(TimelineView.LIBRARY)
                    .first()
                    .size,
            )
        }
    }

    @Test
    fun `what was never sent is counted while the sign-in is expired`() =
        test { libraries ->
            assertEquals(0, libraries.unsent(ME))
            assertEquals("asking leaves nothing behind", setOf<String>(), stored().first())
            val first = signedIn(ME)
            session.value = first
            libraries.of(ME).change(listOf(AlbumChange.Create("Porto"), AlbumChange.Create("Lisbon")))
            session.value = SessionState.Expired(url, first.me)
            libraries.closed()
            assertEquals(2, libraries.unsent(ME))
            assertEquals(0, libraries.unsent(id(9)))
        }

    @Test
    fun `a damaged store has nothing to send`() {
        val directory = files.resolve("libraries/$ME").apply { mkdirs() }
        directory.resolve("library.sqlite").writeBytes(ByteArray(8192) { 7 })
        test { assertEquals(0, it.unsent(ME)) }
    }

    private suspend fun eventually(holds: () -> Boolean) {
        while (!holds()) delay(5)
    }
}
