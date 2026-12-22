package elea.android.ui.signin

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import elea.core.BrowserSignIn
import elea.core.Problem
import elea.core.ServerAddress
import elea.core.Session
import elea.core.parseServerAddress
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl

/** The sign-in as far as it has come. It lives through a rotation; [server] also through the end of the process. */
class SignInViewModel(
    private val session: Session,
    private val browser: BrowserSignIn,
    private val saved: SavedStateHandle,
    private val deviceName: String,
    private val checkServer: suspend (HttpUrl) -> Problem?,
) : ViewModel() {
    /** Never saved with the state of the screen, which the system keeps in a file. */
    val password = TextFieldState()

    var server: HttpUrl?
        get() = saved.get<String>(SERVER)?.toHttpUrl()
        set(value) {
            saved[SERVER] = value?.toString()
        }

    var busy by mutableStateOf(false)
        private set
    var problem by mutableStateOf<Problem?>(null)
        private set
    var addressProblem by mutableStateOf<ServerAddress.Reason?>(null)
        private set

    private val accepted = Channel<Unit>(Channel.CONFLATED)

    /** Emits once a server turned out to be one to sign in to. */
    val serverAccepted = accepted.receiveAsFlow()

    private var opensBrowser = false

    /** Reads [address] and answers with it when it can be a server's. */
    fun read(address: String): HttpUrl? =
        when (val read = parseServerAddress(address)) {
            is ServerAddress.Valid -> {
                read.url
            }

            is ServerAddress.Invalid -> {
                addressProblem = read.reason
                null
            }
        }

    fun check(url: HttpUrl) =
        work {
            checkServer(url).also {
                if (it == null) {
                    server = url
                    accepted.send(Unit)
                }
            }
        }

    fun signIn(
        url: HttpUrl,
        username: String,
    ) = work {
        session.signIn(url, username, password.text.toString(), deviceName).also {
            if (it == null) password.clearText()
        }
    }

    fun signInWithBrowser(url: HttpUrl) {
        clearProblems()
        opensBrowser = true
        browser.start(url, deviceName)
    }

    /** True once after the person asked for the browser: it must not open again when the screen is only redrawn. */
    fun takeOpensBrowser(): Boolean = opensBrowser.also { opensBrowser = false }

    fun fail(reason: Problem) {
        problem = reason
    }

    /** The person changes what they typed or tries again. */
    fun clearProblems() {
        problem = null
        addressProblem = null
        browser.dismissFailure()
    }

    private fun work(attempt: suspend () -> Problem?) {
        if (busy) return
        clearProblems()
        busy = true
        viewModelScope.launch {
            problem = attempt()
            busy = false
        }
    }

    private companion object {
        const val SERVER = "server"
    }
}
