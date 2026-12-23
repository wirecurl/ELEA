package elea.core

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.time.Duration.Companion.seconds

/**
 * What the browser shows on the page it lands on, in the app's language: [done] once the answer reached the app with a
 * link [back] to it, [refused] for a request the app does not wait for.
 */
public data class BrowserPages(
    val done: String,
    val refused: String,
    val back: Link,
) {
    public data class Link(
        val label: String,
        val target: String,
    )
}

/**
 * The listener on 127.0.0.1 that the browser brings the server's answer to (RFC 8252). The answer counts only with the
 * `state` this app made, and its code is worth nothing without the PKCE verifier, which never leaves the app.
 */
internal class Loopback private constructor(
    private val socket: ServerSocket,
) : Closeable by socket {
    val port: Int get() = socket.localPort

    /** Where the server sends the browser with its answer. */
    val redirectUri: String get() = "http://127.0.0.1:$port$CALLBACK"

    /**
     * Answers the browser until a request to the callback carries [state], then closes the port and returns its code,
     * or null when the person cancelled. Other requests are refused and the wait goes on.
     */
    suspend fun await(
        state: String,
        pages: BrowserPages,
    ): String? {
        val answered = CompletableDeferred<Answer>()
        val claimed = AtomicBoolean()
        // Browsers open connections ahead of time and leave them idle; those must not use up the app's own threads.
        val connections = Dispatchers.IO.limitedParallelism(MAX_CONNECTIONS)
        return closing(socket) {
            coroutineScope {
                val accepting =
                    launch(Dispatchers.IO) {
                        while (true) {
                            val connection =
                                try {
                                    socket.accept()
                                } catch (e: IOException) {
                                    // Only the end of the wait closes it, which this loop may hear of a moment later.
                                    if (socket.isClosed) awaitCancellation()
                                    throw e
                                }
                            launch(connections) {
                                closing(connection) {
                                    // A browser that goes away early ends the connection; nothing to report.
                                    runCatchingIo { serve(connection, state, pages, claimed, answered) }
                                }
                            }
                        }
                    }
                answered.await().also {
                    accepting.cancel()
                    socket.close()
                }
            }
        }.code
    }

    private fun serve(
        connection: Socket,
        state: String,
        pages: BrowserPages,
        claimed: AtomicBoolean,
        answered: CompletableDeferred<Answer>,
    ) {
        connection.soTimeout = IDLE_CONNECTION.inWholeMilliseconds.toInt()
        val request = readHead(connection.getInputStream()) ?: return
        val answer = read(request, state)?.takeIf { claimed.compareAndSet(false, true) }
        try {
            val page = if (answer != null) response("200 OK", pages.done, pages.back) else refusal(pages)
            connection.getOutputStream().run {
                write(page)
                flush()
            }
            connection.shutdownOutput()
        } finally {
            answer?.let(answered::complete)
        }
    }

    private class Answer(
        val code: String?,
    )

    internal companion object {
        private const val CALLBACK = "/callback"
        private const val MAX_CONNECTIONS = 32
        private const val MAX_HEAD = 32 * 1024
        private val IDLE_CONNECTION = 30.seconds

        /** Listens on [port] of 127.0.0.1, which only this device reaches; on a free one when it is 0. */
        suspend fun bind(port: Int = 0): Loopback =
            withContext(Dispatchers.IO) {
                Loopback(ServerSocket(port, 50, InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))))
            }

        /** The request line, once the whole head has arrived; null when it does not come or is none. */
        private fun readHead(input: InputStream): String? {
            val head = StringBuilder()
            while (!head.endsWith("\r\n\r\n")) {
                val byte = input.read()
                if (byte < 0 || head.length >= MAX_HEAD) return null
                head.append(byte.toChar())
            }
            return head.substring(0, head.indexOf("\r\n"))
        }

        /** The answer a request brings, if it is the one the app waits for. */
        private fun read(
            requestLine: String,
            state: String,
        ): Answer? {
            val (method, target) = requestLine.split(' ').takeIf { it.size == 3 } ?: return null
            if (method != "GET" || target.substringBefore('?') != CALLBACK) return null
            val url = "http://127.0.0.1$target".toHttpUrlOrNull()?.takeIf { it.queryParameter("state") == state }
            val code = url?.queryParameter("code")
            val error = url?.queryParameter("error")
            return when {
                error == null && !code.isNullOrEmpty() -> Answer(code)
                error != null && code == null -> Answer(null)
                else -> null
            }
        }

        private fun refusal(pages: BrowserPages) = response("404 Not Found", pages.refused, null)

        private fun response(
            status: String,
            text: String,
            link: BrowserPages.Link?,
        ): ByteArray {
            val body = page(text, link).encodeToByteArray()
            val head =
                """
                HTTP/1.1 $status
                Content-Type: text/html; charset=utf-8
                Content-Length: ${body.size}
                Cache-Control: no-store
                Referrer-Policy: no-referrer
                Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'
                Connection: close
                """.trimIndent().replace("\n", "\r\n") + "\r\n\r\n"
            return head.encodeToByteArray() + body
        }

        /** A page that shows [text], in the browser's light or dark scheme. */
        private fun page(
            text: String,
            link: BrowserPages.Link?,
        ): String {
            val back = link?.let { "<p><a href=\"${it.target.escaped()}\">${it.label.escaped()}</a></p>" }.orEmpty()
            return "<!doctype html><html><head><meta charset=\"utf-8\">" +
                "<meta name=\"viewport\" content=\"width=device-width\"><title>${text.escaped()}</title>" +
                "<style>:root{color-scheme:light dark}body{font:1.1rem system-ui,sans-serif;display:grid;" +
                "place-content:center;min-height:90vh;margin:0 1rem;text-align:center}" +
                "a{display:inline-block;padding:.8rem 1.4rem;border-radius:99rem;background:CanvasText;color:Canvas;" +
                "text-decoration:none}</style></head><body><p>${text.escaped()}</p>$back</body></html>"
        }

        private fun String.escaped() =
            replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")

        /** Closes [resource] once [block] is done, or at once when cancelled, which ends a blocking call on it. */
        private suspend fun <T> closing(
            resource: Closeable,
            block: suspend () -> T,
        ): T =
            coroutineScope {
                val closer =
                    launch(Dispatchers.IO, CoroutineStart.UNDISPATCHED) {
                        try {
                            awaitCancellation()
                        } finally {
                            resource.close()
                        }
                    }
                try {
                    block()
                } finally {
                    closer.cancel()
                }
            }

        private inline fun runCatchingIo(block: () -> Unit) {
            try {
                block()
            } catch (_: IOException) {
            }
        }
    }
}
