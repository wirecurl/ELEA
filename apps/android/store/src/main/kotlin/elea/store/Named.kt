package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import okhttp3.Request
import okio.ByteString.Companion.toByteString

private val SHA256 = Regex("[0-9a-f]{64}")

/**
 * What the server has at a [path] under the SHA-256 of its content; null when it has nothing there or something else,
 * which would be kept for as long as something needs it. Fails with an [ApiException].
 */
internal suspend fun ApiClient.named(
    sha256: String,
    path: String,
): ByteArray? {
    // It would be another address.
    if (!SHA256.matches(sha256)) return null
    val content =
        try {
            exchange(Request.Builder().url(url(path)).build()) { it.body.bytes() }
        } catch (e: ApiException.Refused) {
            if (e.status == 404) return null else throw e
        }
    return content.takeIf { it.toByteString().sha256().hex() == sha256 }
}
