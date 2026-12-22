package elea.core

import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64

/** The secrets of a sign-in through the browser (RFC 7636). */
internal object Pkce {
    private val base64 = Base64.getUrlEncoder().withoutPadding()

    /** 32 random bytes in unpadded base64url: a verifier or a `state`. */
    fun secret(): String = base64.encodeToString(ByteArray(32).also(SecureRandom()::nextBytes))

    /** The challenge (S256) of [verifier]. */
    fun challenge(verifier: String): String =
        base64.encodeToString(MessageDigest.getInstance("SHA-256").digest(verifier.encodeToByteArray()))
}
