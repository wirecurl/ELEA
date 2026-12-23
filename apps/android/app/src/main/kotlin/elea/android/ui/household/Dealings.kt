package elea.android.ui.household

import androidx.annotation.StringRes
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import elea.core.ApiException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

/** What came of a request, to tell in a few words. */
internal sealed interface Outcome {
    /** The [text] with the [name] it is about, if any. */
    data class Done(
        @StringRes val text: Int,
        val name: String? = null,
    ) : Outcome

    data class Failed(
        val failure: ApiException,
    ) : Outcome
}

/**
 * What a page asks the user, a [Q], and then the server, one request at a time. A question stays open until the server
 * did as answered, and says why it did not.
 */
internal class Dealings<Q : Any> : ViewModel() {
    var question by mutableStateOf<Q?>(null)
        private set
    var busy by mutableStateOf(false)
        private set

    /** Why the server did not do what the open question was answered with. */
    var failure by mutableStateOf<ApiException?>(null)
        private set

    private val told = Channel<Outcome>(Channel.UNLIMITED)

    /** What came of the requests, but for the failures the open question tells. */
    val outcomes: Flow<Outcome> = told.receiveAsFlow()

    fun ask(question: Q) = change(question)

    fun dismiss() = change(null)

    private fun change(to: Q?) {
        if (busy) return
        question = to
        failure = null
    }

    /** Sends a [request], after which it is [done]; without that, what changes on the page says enough. */
    fun send(
        done: Outcome.Done? = null,
        request: suspend () -> Unit,
    ) {
        if (busy) return
        busy = true
        failure = null
        viewModelScope.launch {
            try {
                request()
                question = null
                done?.let { told.send(it) }
            } catch (e: ApiException) {
                if (question == null) told.send(Outcome.Failed(e)) else failure = e
            }
            busy = false
        }
    }
}

/** Something that only the server knows. */
internal class Asked<T : Any>(
    private val load: suspend () -> T,
) : ViewModel() {
    /** Null until it is there; what came last stays while it is asked for again. */
    var value by mutableStateOf<T?>(null)
        private set
    var failure by mutableStateOf<ApiException?>(null)
        private set

    /** Takes what the user just made of it. */
    fun set(value: T) {
        this.value = value
        failure = null
    }

    fun load() {
        failure = null
        viewModelScope.launch {
            try {
                value = load.invoke()
            } catch (e: ApiException) {
                failure = e
            }
        }
    }
}
