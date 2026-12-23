package elea.backup

import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import elea.media.Clock
import elea.media.hex
import java.security.MessageDigest

internal fun record(
    clock: Clock,
    path: String = ":memory:",
) = Record(BundledSQLiteDriver(), path, clock)

internal fun sha256(bytes: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(bytes).hex()

/** What passes for a photo, for it begins like one. */
internal fun jpeg(text: String): ByteArray = byteArrayOf(-1, -40, -1) + text.encodeToByteArray()
