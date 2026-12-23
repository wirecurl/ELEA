package elea.core

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.net.InetAddress
import java.net.ServerSocket
import java.time.Clock
import java.time.Duration
import java.time.Instant
import java.time.ZoneOffset
import kotlin.time.Duration.Companion.seconds

class BrowserSignInTest {
    @get:Rule
    val folder = TemporaryFolder()
    private val server = FakeServer()
    private val files by lazy { SessionFiles(folder.root, FakeBox()) }
    private var now = Instant.parse("2026-01-01T12:00:00Z")
    private val clock
        get() = Clock.fixed(now, ZoneOffset.UTC)

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    /** The app as a new process has it. */
    private class Process(
        scope: CoroutineScope,
        files: SessionFiles,
        clock: Clock,
    ) {
        var answers = 0
        val session = Session(OkHttpClient(), files, scope)
        val browser =
            BrowserSignIn(
                OkHttpClient(),
                session,
                files,
                scope,
                { BrowserPages("done", "refused", BrowserPages.Link("back", "elea:")) },
                clock,
            ) { answers += 1 }

        suspend inline fun <reified S : BrowserSignInState> awaitState(): S =
            withTimeout(5.seconds) { browser.state.first { it is S } as S }
    }

    private suspend fun CoroutineScope.process() = Process(this, files, clock).apply { session.restore() }

    private suspend fun Process.startSignIn(): BrowserSignInState.Waiting {
        browser.start(server.url, "Anna's phone")
        return awaitState<BrowserSignInState.Waiting>()
    }

    /** Where the server would send the browser. */
    private suspend fun callback(query: String): HttpUrl {
        val pending = checkNotNull(files.loadSignIn())
        return "http://127.0.0.1:${pending.port}/callback?state=${pending.state}&$query".toHttpUrl()
    }

    private suspend fun open(url: HttpUrl) =
        withContext(Dispatchers.IO) {
            OkHttpClient().newCall(Request.Builder().url(url).build()).execute().use { it.code }
        }

    private suspend fun Process.awaitSignedIn() =
        withTimeout(5.seconds) { session.state.first { it is SessionState.SignedIn } as SessionState.SignedIn }

    @Test
    fun `signs in with the code the browser brings`() =
        runBlocking {
            val process = process()

            val waiting = process.startSignIn()
            assertEquals("${server.url}app-sign-in?request=r", waiting.page)
            assertEquals(200, open(callback("code=the-code")))

            assertEquals("Anna's phone", process.awaitSignedIn().device.name)
            process.awaitState<BrowserSignInState.Idle>()
            assertEquals(1, process.answers)
            assertNull(files.loadSignIn())
        }

    @Test
    fun `goes on after the process was ended`() =
        runBlocking {
            val first = Process(CoroutineScope(coroutineContext + Job()), files, clock)
            first.session.restore()
            first.startSignIn()
            val pending = checkNotNull(files.loadSignIn())
            val url = callback("code=the-code")
            // An ended process cleans nothing up.
            first.browser.cancel()
            withTimeout(5.seconds) { while (files.loadSignIn() != null) yield() }
            files.saveSignIn(pending)

            val second = process()
            second.browser.resume()
            second.awaitState<BrowserSignInState.Waiting>()
            open(url)

            second.awaitSignedIn()
            // It forgets what it went on with after it signed in.
            second.awaitState<BrowserSignInState.Idle>()
            assertNull(files.loadSignIn())
        }

    @Test
    fun `has nothing to go on with after a normal start`() =
        runBlocking {
            val process = process()

            process.browser.resume()
            coroutineContext.job.children.forEach { it.join() }

            assertEquals(BrowserSignInState.Idle, process.browser.state.value)
        }

    @Test
    fun `does not go on after ten minutes`() =
        runBlocking {
            val process = process()
            process.startSignIn()
            val pending = checkNotNull(files.loadSignIn())
            process.browser.cancel()
            withTimeout(5.seconds) { while (files.loadSignIn() != null) yield() }
            files.saveSignIn(pending)
            now += Duration.ofMinutes(11)

            val later = process()
            later.browser.resume()

            assertEquals(Problem.TimedOut, later.awaitState<BrowserSignInState.Failed>().problem)
        }

    @Test
    fun `says so when the port is taken by then`() =
        runBlocking {
            val taken = withContext(Dispatchers.IO) { ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")) }
            files.saveSignIn(
                PendingSignIn(server.url.toString(), "page", taken.localPort, "s", "v", "phone", clock.millis()),
            )

            val process = process()
            process.browser.resume()

            assertEquals(Problem.Expired, process.awaitState<BrowserSignInState.Failed>().problem)
            taken.close()
        }

    @Test
    fun `tells a cancelled sign-in, a spent code and a server that does not answer`() =
        runBlocking {
            val process = process()

            process.startSignIn()
            open(callback("error=access_denied"))
            assertEquals(Problem.Cancelled, process.awaitState<BrowserSignInState.Failed>().problem)

            process.startSignIn()
            open(callback("code=another"))
            assertEquals(Problem.Expired, process.awaitState<BrowserSignInState.Failed>().problem)

            server.close()
            process.browser.start(server.url, "phone")
            process.awaitState<BrowserSignInState.Starting>()
            assertEquals(Problem.Unreachable, process.awaitState<BrowserSignInState.Failed>().problem)
            process.browser.dismissFailure()
            assertEquals(BrowserSignInState.Idle, process.browser.state.value)
            assertEquals(SessionState.SignedOut, process.session.state.value)
        }

    @Test
    fun `cancelling stops listening and forgets the sign-in`() =
        runBlocking {
            val process = process()
            process.startSignIn()
            val url = callback("code=the-code")

            process.browser.cancel()
            coroutineContext.job.cancelChildrenAndWait()

            assertEquals(BrowserSignInState.Idle, process.browser.state.value)
            assertEquals(0, process.answers)
            assertNull(files.loadSignIn())
            assertTrue(runCatching { open(url) }.isFailure)
        }

    @Test
    fun `starting again replaces the sign-in of before`() =
        runBlocking {
            val process = process()
            process.startSignIn()
            val old = callback("code=the-code")

            process.browser.start(server.url, "phone")
            withTimeout(5.seconds) {
                while (files.loadSignIn()?.port.let { it == null || it == old.port }) yield()
            }
            process.awaitState<BrowserSignInState.Waiting>()

            assertTrue(runCatching { open(old) }.isFailure)
            open(callback("code=the-code"))
            assertEquals("phone", process.awaitSignedIn().device.name)
        }

    private suspend fun Job.cancelChildrenAndWait() {
        val all = children.toList()
        cancelChildren()
        all.forEach { it.join() }
    }
}
