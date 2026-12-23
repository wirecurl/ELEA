package elea.store

import elea.core.ApiException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.time.Duration.Companion.seconds

/** What asks the server for changes at once, instead of queueing them, needs of its library. */
internal interface Requests {
    val scope: CoroutineScope

    /** What [ask] gets, noticing when the device was signed out. */
    suspend fun <T> answered(ask: suspend () -> T): T

    suspend fun refresh()
}

private val LONGEST_REFRESH = 5.seconds

/** Has the server make a change and waits, but not for long, until the phone knows what came of it. */
internal suspend fun <T> Requests.change(ask: suspend () -> T): T {
    fun refreshing(): Job = scope.launch { refresh() }
    val answer =
        try {
            answered(ask)
        } catch (e: ApiException.Refused) {
            // Things are not as the user saw them.
            refreshing()
            throw e
        }
    withTimeoutOrNull(LONGEST_REFRESH) { refreshing().join() }
    return answer
}
