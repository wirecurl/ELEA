package elea.core

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import java.io.IOException
import java.time.Clock
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource

public sealed interface BrowserSignInState {
    public data object Idle : BrowserSignInState

    /** The server is being asked for the page to open. */
    public data object Starting : BrowserSignInState

    /** The person signs in on [page], in the browser. */
    public data class Waiting(
        val server: HttpUrl,
        val page: String,
    ) : BrowserSignInState

    /** The browser brought the answer. */
    public data object Finishing : BrowserSignInState

    public data class Failed(
        val problem: Problem,
    ) : BrowserSignInState
}

/**
 * Signs in through the browser. It belongs to the process, not to a screen, and goes on after the process was ended
 * while the browser was in front. [scope] must run on a single thread, such as the main one; so must every call.
 * [onAnswered] is called when the browser has brought its answer and has nothing left to do.
 */
public class BrowserSignIn(
    private val http: OkHttpClient,
    private val session: Session,
    private val files: SessionFiles,
    private val scope: CoroutineScope,
    private val pages: () -> BrowserPages,
    private val clock: Clock = Clock.systemUTC(),
    private val onAnswered: () -> Unit,
) {
    private val _state = MutableStateFlow<BrowserSignInState>(BrowserSignInState.Idle)
    public val state: StateFlow<BrowserSignInState> = _state.asStateFlow()
    private var job: Job? = null

    public fun start(
        server: HttpUrl,
        deviceName: String,
    ): Unit =
        run {
            _state.value = BrowserSignInState.Starting
            Loopback.bind().use { loopback ->
                val verifier = Pkce.secret()
                val state = Pkce.secret()
                val challenge = Pkce.challenge(verifier)
                val page =
                    ApiClient(http, server, token = null)
                        .startAppSignIn(loopback.redirectUri, state, challenge, deviceName)
                        .toString()
                val startedAt = clock.millis()
                val pending =
                    PendingSignIn(server.toString(), page, loopback.port, state, verifier, deviceName, startedAt)
                try {
                    files.saveSignIn(pending)
                } catch (_: IOException) {
                    return@run Problem.NotStored
                }
                finish(loopback, pending)
            }
        }

    /** Goes on waiting on the same port for the browser of a sign-in that an ended process left behind, if any. */
    public fun resume(): Unit =
        run {
            val pending = files.loadSignIn() ?: return@run null
            if (session.state.value is SessionState.SignedIn) return@run null
            Loopback.bind(pending.port).use { finish(it, pending) }
        }

    /** Stops waiting. */
    public fun cancel() {
        job?.cancel()
        _state.value = BrowserSignInState.Idle
    }

    public fun dismissFailure() {
        if (_state.value is BrowserSignInState.Failed) _state.value = BrowserSignInState.Idle
    }

    /** The page could not be shown in any browser. */
    public fun fail(problem: Problem) {
        job?.cancel()
        _state.value = BrowserSignInState.Failed(problem)
    }

    /** Runs [attempt] in place of the one before; it answers with what went wrong. */
    private fun run(attempt: suspend () -> Problem?) {
        val before = job
        before?.cancel()
        job =
            scope.launch {
                before?.join()
                val problem =
                    try {
                        attempt()
                    } catch (e: ApiException) {
                        e.problem()
                    } catch (_: IOException) {
                        // The port is taken by now, or listening on it broke off.
                        Problem.Expired
                    } finally {
                        withContext(NonCancellable) { forgetPending() }
                    }
                ensureActive()
                _state.value = problem?.let(BrowserSignInState::Failed) ?: BrowserSignInState.Idle
            }
    }

    private suspend fun finish(
        loopback: Loopback,
        pending: PendingSignIn,
    ): Problem? {
        val server = pending.server.toHttpUrl()
        val left = TIMEOUT - (clock.millis() - pending.startedAt).milliseconds
        _state.value = BrowserSignInState.Waiting(server, pending.page)
        val answer =
            withTimeoutOrNull(left.coerceAtMost(TIMEOUT)) { Answer(loopback.await(pending.state, pages())) }
                ?: return Problem.TimedOut
        onAnswered()
        val code = answer.code ?: return Problem.Cancelled
        _state.value = BrowserSignInState.Finishing
        return session.adopt(server, exchange(server, code, pending.verifier), pending.deviceName)
    }

    /** An app that was just in the background may find the network closed to it for a moment. */
    private suspend fun exchange(
        server: HttpUrl,
        code: String,
        verifier: String,
    ): DeviceCreated {
        val api = ApiClient(http, server, token = null)
        val since = TimeSource.Monotonic.markNow()
        while (true) {
            try {
                return api.createDeviceFromCode(code, verifier)
            } catch (e: ApiException.Unreachable) {
                if (since.elapsedNow() >= CODE_LIFETIME) throw e
                delay(RETRY)
            }
        }
    }

    private suspend fun forgetPending() {
        try {
            files.saveSignIn(null)
        } catch (_: IOException) {
            // It counts for ten minutes only, and the server takes its code once.
        }
    }

    private class Answer(
        val code: String?,
    )

    private companion object {
        /** How long the person has in the browser; the server forgets the sign-in after as long. */
        val TIMEOUT = 10.minutes

        /** Shorter than the minute the server takes the code for. */
        val CODE_LIFETIME = 30.seconds
        val RETRY = 1.seconds
    }
}
