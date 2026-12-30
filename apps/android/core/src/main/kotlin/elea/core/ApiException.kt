package elea.core

import java.io.IOException
import kotlin.time.Duration

/** Why a request to the server failed. */
public sealed class ApiException(
    message: String,
    cause: Throwable? = null,
) : Exception(message, cause) {
    /** No answer arrived: offline, a wrong address, or a connection that broke off. */
    public class Unreachable(
        override val cause: IOException,
    ) : ApiException("the server cannot be reached", cause)

    /** The server refused the request; [code] is the stable code that clients translate. */
    public class Refused(
        public val status: Int,
        public val code: String,
        public val assetIds: List<String>,
        public val retryAfter: Duration?,
        message: String,
    ) : ApiException("$status $code: $message")

    /** Whether the server is there, but not the disk or network storage that it keeps the originals on. */
    public val isOriginalsAway: Boolean
        get() = this is Refused && code == "originals_unavailable"

    /** Something answered, but not as an Elea server does, such as a proxy with a page of its own. */
    public class Unexpected(
        public val status: Int,
        cause: Throwable? = null,
    ) : ApiException("unexpected answer with status $status", cause)
}
