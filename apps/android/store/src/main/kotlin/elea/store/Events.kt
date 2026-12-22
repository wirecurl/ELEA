package elea.store

import elea.core.ApiClient
import okhttp3.Request
import okio.BufferedSource
import okio.EOFException
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

/** The server sends a comment every 25 seconds, so a stream this quiet is gone. */
private val SILENCE = 60.seconds

/** The longest line the stream may send; the server's are a few dozen bytes. */
private const val MAX_LINE = 64 * 1024L

/** Follows the change events of the server and calls [changed] for each, until the stream ends. */
internal suspend fun ApiClient.changeEvents(changed: () -> Unit) {
    val request =
        Request
            .Builder()
            .url(url("api/events"))
            .header("Accept", "text/event-stream")
            .build()
    exchange(request, SILENCE) { response -> readEvents(response.body.source(), changed) }
}

internal fun readEvents(
    source: BufferedSource,
    changed: () -> Unit,
) {
    var event = ""
    var hasData = false
    while (!source.exhausted()) {
        val line =
            try {
                source.readUtf8LineStrict(MAX_LINE)
            } catch (_: EOFException) {
                return
            }
        when {
            // An event is complete at the blank line after it, and only when it carried data.
            line.isEmpty() -> {
                if (hasData && event == "change") changed()
                event = ""
                hasData = false
            }

            line.startsWith("event:") -> {
                event = line.removePrefix("event:").removePrefix(" ")
            }

            line.startsWith("data:") -> {
                hasData = true
            }
        }
    }
}

/** How long to wait after so many failures in a row: 2, 4, 8 and so on up to 300 seconds. */
internal fun backoff(failures: Int): Duration = minOf(300.seconds, (1 shl failures.coerceIn(1, 9)).seconds)
