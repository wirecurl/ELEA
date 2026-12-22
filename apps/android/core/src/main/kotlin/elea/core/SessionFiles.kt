package elea.core

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.Base64

/** Encrypts what must not be readable in a file. */
public interface SecretBox {
    /** Fails with an [IOException] when the key cannot be used. */
    public fun seal(plain: ByteArray): ByteArray

    /** Null when the box did not seal it, or its key is gone. */
    public fun open(sealed: ByteArray): ByteArray?
}

internal data class SavedAccount(
    val server: HttpUrl,
    val me: Me,
    val device: SignedInDevice,
    /** Null once the server signed the device out. */
    val token: String?,
) {
    override fun toString() = "SavedAccount($server, ${me.id})"
}

/** A sign-in that waits for the browser; it outlives the app's process, which Android may end meanwhile. */
@Serializable
internal class PendingSignIn(
    val server: String,
    val page: String,
    val port: Int,
    val state: String,
    val verifier: String,
    val deviceName: String,
    val startedAt: Long,
)

/** The account and a pending sign-in, as files in [directory] whose secrets are sealed by [box]. */
public class SessionFiles(
    private val directory: File,
    private val box: SecretBox,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    private val account get() = directory.resolve("account.json")
    private val signIn get() = directory.resolve("sign-in")

    /** Without its key the token is lost, and the account reads as one the server signed out. */
    internal suspend fun loadAccount(): SavedAccount? =
        withContext(io) {
            val stored = account.readOrNull()?.let { decode<StoredAccount>(it) } ?: return@withContext null
            val server = stored.server.toHttpUrlOrNull() ?: return@withContext null
            val token =
                stored.sealedToken
                    ?.let(::fromBase64)
                    ?.let(box::open)
                    ?.decodeToString()
            SavedAccount(server, stored.me, SignedInDevice(stored.deviceId, stored.deviceName), token)
        }

    internal suspend fun saveAccount(saved: SavedAccount?): Unit =
        withContext(io) {
            val stored =
                saved?.run {
                    val sealed = token?.let { Base64.getEncoder().encodeToString(box.seal(it.encodeToByteArray())) }
                    StoredAccount(server.toString(), me, device.id, device.name, sealed)
                }
            account.replace(stored?.let { JSON.encodeToString(it).encodeToByteArray() })
        }

    /** Changes what is stored; a write that fails leaves what was there, which the server corrects at the next start. */
    internal suspend fun updateAccount(change: (SavedAccount) -> SavedAccount) {
        val saved = loadAccount() ?: return
        try {
            saveAccount(change(saved))
        } catch (_: IOException) {
        }
    }

    internal suspend fun loadSignIn(): PendingSignIn? =
        withContext(io) { signIn.readOrNull()?.let(box::open)?.let { decode<PendingSignIn>(it) } }

    internal suspend fun saveSignIn(pending: PendingSignIn?): Unit =
        withContext(io) {
            signIn.replace(pending?.let { box.seal(JSON.encodeToString(it).encodeToByteArray()) })
        }

    private fun File.readOrNull(): ByteArray? =
        try {
            takeIf { exists() }?.readBytes()
        } catch (_: IOException) {
            null
        }

    /** Replaces the whole file or, when anything goes wrong, nothing of it. */
    private fun File.replace(content: ByteArray?) {
        if (content == null) {
            Files.deleteIfExists(toPath())
            return
        }
        Files.createDirectories(directory.toPath())
        val written = resolveSibling("$name.new")
        FileOutputStream(written).use {
            it.write(content)
            it.fd.sync()
        }
        Files.move(written.toPath(), toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
    }

    @Serializable
    private class StoredAccount(
        val server: String,
        val me: Me,
        val deviceId: String,
        val deviceName: String,
        val sealedToken: String?,
    )

    private companion object {
        val JSON = Json { ignoreUnknownKeys = true }

        fun fromBase64(text: String): ByteArray? =
            try {
                Base64.getDecoder().decode(text)
            } catch (_: IllegalArgumentException) {
                null
            }

        inline fun <reified T> decode(json: ByteArray): T? =
            try {
                JSON.decodeFromString<T>(json.decodeToString())
            } catch (_: SerializationException) {
                null
            }
    }
}
