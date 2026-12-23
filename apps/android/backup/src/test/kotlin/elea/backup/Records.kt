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
