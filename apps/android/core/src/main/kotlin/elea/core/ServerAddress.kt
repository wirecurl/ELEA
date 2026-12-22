package elea.core

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.net.InetAddress
import java.net.UnknownHostException

/** What a typed server address turned out to be. */
public sealed interface ServerAddress {
    /** The base address that API paths are appended to. */
    public data class Valid(
        val url: HttpUrl,
    ) : ServerAddress

    public data class Invalid(
        val reason: Reason,
    ) : ServerAddress

    public enum class Reason {
        EMPTY,
        MALFORMED,
        UNSUPPORTED_SCHEME,

        /** Plain HTTP to a host outside the local network, which would show the device token to everyone on the way. */
        PLAIN_HTTP,
        CREDENTIALS,
        QUERY_OR_FRAGMENT,
    }
}

/**
 * Reads the address of a server as a person types it, such as `photos.example.com`, `https://photos.example.com/api/`
 * or `http://192.168.1.5:8470`. Without a scheme it is HTTPS; plain HTTP is only for hosts on the local network.
 */
public fun parseServerAddress(input: String): ServerAddress {
    val typed = input.trim()
    if (typed.isEmpty()) return ServerAddress.Invalid(ServerAddress.Reason.EMPTY)
    val scheme = typed.substringBefore("://", missingDelimiterValue = "https").lowercase()
    if (scheme != "https" && scheme != "http") return ServerAddress.Invalid(ServerAddress.Reason.UNSUPPORTED_SCHEME)

    val url = (if ("://" in typed) typed else "https://$typed").toHttpUrlOrNull()
    if (url == null || url.host.isAmbiguousNumber()) return ServerAddress.Invalid(ServerAddress.Reason.MALFORMED)
    val refused =
        when {
            url.scheme == "http" && !url.isLocal -> ServerAddress.Reason.PLAIN_HTTP
            url.username.isNotEmpty() || url.password.isNotEmpty() -> ServerAddress.Reason.CREDENTIALS
            url.query != null || url.fragment != null -> ServerAddress.Reason.QUERY_OR_FRAGMENT
            else -> null
        }
    if (refused != null) return ServerAddress.Invalid(refused)
    val path = url.encodedPath.trimEnd('/').removeSuffix("/api")
    return ServerAddress.Valid(url.newBuilder().encodedPath("$path/").build())
}

/**
 * Whether the host is on the local network, where plain HTTP is allowed: a private, loopback or link-local address, a
 * name without dots or one under a local suffix such as `.lan`.
 */
public val HttpUrl.isLocal: Boolean
    get() {
        val host = host.trimEnd('.')
        val octets = host.ipv4Octets()
        return when {
            ':' in host -> isLocalIpv6(host)
            octets != null -> isLocalIpv4(octets)
            else -> '.' !in host || LOCAL_SUFFIXES.any(host::endsWith)
        }
    }

/**
 * Whether connecting to the host means connecting to the local network, which Android asks the person about: its
 * address is a private or link-local one, whatever the name. False when the name leads nowhere, and for this device.
 */
public suspend fun HttpUrl.isOnLocalNetwork(
    resolve: (String) -> List<InetAddress> = { InetAddress.getAllByName(it).asList() },
): Boolean =
    withContext(Dispatchers.IO) {
        val addresses =
            try {
                resolve(host)
            } catch (_: UnknownHostException) {
                // Resolving a name of the local network may itself need the permission.
                return@withContext isLocal
            }
        addresses.any { it.isSiteLocalAddress || it.isLinkLocalAddress || it.isUniqueLocal }
    }

private val InetAddress.isUniqueLocal get() = address.size == 16 && address.first().toInt() and 0xFE == 0xFC

private val LOCAL_SUFFIXES = listOf(".localhost", ".local", ".lan", ".home.arpa")

private fun isLocalIpv4(octets: List<Int>): Boolean {
    val (first, second) = octets
    return first == 127 ||
        first == 10 ||
        (first == 172 && second in 16..31) ||
        (first == 192 && second == 168) ||
        (first == 169 && second == 254)
}

private fun isLocalIpv6(host: String): Boolean {
    // The host is a checked literal, so nothing is looked up.
    val address = InetAddress.getByName(host)
    return address.isLoopbackAddress || address.isLinkLocalAddress || address.isUniqueLocal
}

private fun String.ipv4Octets(): List<Int>? {
    val octets = split('.').map { part -> part.toIntOrNull()?.takeIf { it in 0..255 && it.toString() == part } }
    return octets.filterNotNull().takeIf { octets.size == 4 && it.size == 4 }
}

/** `134744072` and `010.8.8.8` are IPv4 addresses to some resolvers, whatever they look like: public ones here. */
private fun String.isAmbiguousNumber(): Boolean {
    val last = trimEnd('.').substringAfterLast('.')
    val number = last.isNotEmpty() && (last.all { it in '0'..'9' } || last.startsWith("0x"))
    return number && ':' !in this && trimEnd('.').ipv4Octets() == null
}
