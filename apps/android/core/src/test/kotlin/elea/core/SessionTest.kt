package elea.core

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield
import mockwebserver3.MockResponse
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import kotlin.time.Duration.Companion.seconds

class SessionTest {
    @get:Rule
    val folder = TemporaryFolder()
    private val server = FakeServer()
    private val box = FakeBox()

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    private fun files() = SessionFiles(folder.root, box)

    /** What a process finds: the files, but nothing in memory. */
    private fun CoroutineScope.session() = Session(OkHttpClient(), files(), this)

    private suspend fun Session.signIn(password: String = "correct") =
        signIn(server.url, " anna ", password, "Anna's phone")

    private suspend inline fun <reified S : SessionState> Session.awaitState(): S =
        withTimeout(5.seconds) { state.first { it is S } as S }

    @Test
    fun `starts signed out on a new device`() =
        runBlocking {
            val session = session()

            assertEquals(SessionState.Starting, session.state.value)
            session.restore()

            assertEquals(SessionState.SignedOut, session.state.value)
        }

    @Test
    fun `signs in and is still signed in after a restart, without the server`() =
        runBlocking {
            assertNull(session().apply { restore() }.signIn())
            server.close()

            val session = session().apply { restore() }

            val state = session.awaitState<SessionState.SignedIn>()
            assertEquals("anna", state.me.username)
            assertEquals(SignedInDevice("device-1", "Anna's phone"), state.device)
            assertEquals(server.url, state.api.server)
        }

    @Test
    fun `sends the token of the restored account and takes over a new name`() =
        runBlocking {
            session().apply { restore() }.signIn()
            server.name = "Anna B."

            val session = session().apply { restore() }
            assertEquals("Anna", session.awaitState<SessionState.SignedIn>().me.name)
            session.refresh()

            assertEquals("Anna B.", session.awaitState<SessionState.SignedIn>().me.name)
            assertEquals("Bearer token-1", server.requests.last().headers["Authorization"])
            assertEquals("Anna B.", files().loadAccount()?.me?.name)
        }

    @Test
    fun `a refused sign-in changes nothing`() =
        runBlocking {
            val session = session().apply { restore() }

            assertEquals(Problem.WrongCredentials, session.signIn("wrong"))

            assertEquals(SessionState.SignedOut, session.state.value)
            assertNull(files().loadAccount())
        }

    @Test
    fun `neither the password nor the token can be read in the files or in a text of the state`() =
        runBlocking {
            val session = session().apply { restore() }
            session.signIn()

            val written =
                folder.root
                    .walk()
                    .filter { it.isFile }
                    .joinToString { it.readText() }
            assertTrue("anna" in written)
            listOf("token-1", "correct").forEach { secret ->
                assertFalse(secret in written)
                assertFalse(secret in session.state.value.toString())
                assertFalse(secret in files().loadAccount().toString())
            }
        }

    @Test
    fun `undoes a sign-in it cannot finish or store`() =
        runBlocking {
            val session = session().apply { restore() }

            server.meFails = true
            assertEquals(Problem.ServerFailed, session.signIn())
            server.meFails = false
            box.broken = true
            assertEquals(Problem.NotStored, session.signIn())

            assertEquals(SessionState.SignedOut, session.state.value)
            assertEquals(emptySet<String>(), server.devices)
        }

    @Test
    fun `a revoked device asks to sign in again, now and after a restart`() =
        runBlocking {
            val session = session().apply { restore() }
            session.signIn()
            server.devices.clear()

            val api = session.awaitState<SessionState.SignedIn>().api
            assertTrue(runCatching { api.get<Me>("api/me") }.isFailure)

            val expired = session.awaitState<SessionState.Expired>()
            assertEquals("anna", expired.me.username)
            assertEquals(server.url, expired.server)
            withTimeout(5.seconds) { while (files().loadAccount()?.token != null) yield() }
            assertEquals(expired, session().apply { restore() }.state.value)
        }

    @Test
    fun `a device revoked while the app was away is noticed when it comes back`() =
        runBlocking {
            session().apply { restore() }.signIn()
            server.devices.clear()

            val session = session()
            val refreshed = launch { session.refresh() }
            session.restore()
            refreshed.join()

            assertEquals("anna", session.awaitState<SessionState.Expired>().me.username)
        }

    @Test
    fun `a refresh without the server or an account changes nothing`() =
        runBlocking {
            val session = session().apply { restore() }
            session.refresh()
            assertEquals(SessionState.SignedOut, session.state.value)

            session.signIn()
            val before = session.state.value
            server.close()
            session.refresh()

            assertEquals(before, session.state.value)
        }

    @Test
    fun `a 401 that is not from Elea does not sign out`() =
        runBlocking {
            val session = session().apply { restore() }
            session.signIn()
            val api = session.awaitState<SessionState.SignedIn>().api
            server.answer = MockResponse(code = 401, body = "<html>Proxy</html>")

            assertTrue(runCatching { api.get<Me>("api/me") }.isFailure)
            server.answer = null
            api.get<Me>("api/me")

            assertTrue(session.state.value is SessionState.SignedIn)
        }

    @Test
    fun `an answer to the token of before does not sign out the new one`() =
        runBlocking {
            val session = session().apply { restore() }
            session.signIn()
            val old = session.awaitState<SessionState.SignedIn>().api
            server.devices.clear()
            session.signIn()
            val new = session.awaitState<SessionState.SignedIn>().api
            assertNotSame(old, new)

            assertTrue(runCatching { old.get<Me>("api/me") }.isFailure)
            new.get<Me>("api/me")

            assertTrue(session.state.value is SessionState.SignedIn)
        }

    @Test
    fun `signing out revokes the device and forgets the account`() =
        runBlocking {
            val session = session().apply { restore() }
            session.signIn()

            assertNull(session.signOut())

            assertEquals(emptySet<String>(), server.devices)
            assertEquals(SessionState.SignedOut, session.state.value)
            assertNull(files().loadAccount())
        }

    @Test
    fun `signing out needs the server`() =
        runBlocking {
            val session = session().apply { restore() }
            session.signIn()
            server.close()

            assertEquals(Problem.Unreachable, session.signOut())

            assertTrue(session.state.value is SessionState.SignedIn)
            assertEquals("token-1", files().loadAccount()?.token)
        }

    @Test
    fun `signing out a device that is revoked already is enough`() =
        runBlocking {
            val session = session().apply { restore() }
            session.signIn()
            server.devices.clear()

            assertNull(session.signOut())

            assertEquals(SessionState.SignedOut, session.state.value)
        }

    @Test
    fun `forgets an account that was signed out, but none that is signed in`() =
        runBlocking {
            val session = session().apply { restore() }
            session.signIn()
            session.forget()
            assertTrue(session.state.value is SessionState.SignedIn)

            server.devices.clear()
            val api = session.awaitState<SessionState.SignedIn>().api
            assertTrue(runCatching { api.get<Me>("api/me") }.isFailure)
            session.awaitState<SessionState.Expired>()
            session.forget()

            assertEquals(SessionState.SignedOut, session.state.value)
            assertNull(files().loadAccount())
        }

    @Test
    fun `a lost key asks to sign in again`() =
        runBlocking {
            session().apply { restore() }.signIn()
            box.lost = true

            val state = session().apply { restore() }.state.value

            assertEquals("anna", (state as SessionState.Expired).me.username)
        }

    @Test
    fun `damaged files read as none`() =
        runBlocking {
            session().apply { restore() }.signIn()
            val account = folder.root.resolve("account.json")
            account.writeText(account.readText().replace(Regex("\"sealedToken\":\"."), "\"sealedToken\":\"!"))
            assertNull(files().loadAccount()?.token)

            account.writeText("{\"server\":")
            assertNull(files().loadAccount())
            folder.root.resolve("sign-in").writeText("nonsense")
            assertNull(files().loadSignIn())
        }
}
