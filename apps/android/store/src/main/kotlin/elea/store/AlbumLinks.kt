package elea.store

import elea.core.ApiClient
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.time.Instant

/** A link that shows an album to people without an account. Its address is known only when it is made. */
@Serializable
public data class AlbumLink(
    val id: String,
    /** The user's own note, such as whom they sent it to. */
    val label: String? = null,
    /** Milliseconds since 1970, as [expiresAt]. */
    @Serializable(InstantText::class) val createdAt: Long,
    @Serializable(InstantText::class) val expiresAt: Long? = null,
    val hasPassword: Boolean,
    val allowDownloads: Boolean,
)

/** What a new link is to be. Not a data class, whose text would show the password. */
public class NewAlbumLink(
    public val label: String?,
    /** Milliseconds since 1970; null for a link that does not expire. */
    public val expiresAt: Long?,
    public val password: String?,
    public val allowDownloads: Boolean,
    /** Needed for a smart album: the user knows that the link goes on to show whatever matches it later. */
    public val acceptsFuturePhotos: Boolean = false,
)

@Serializable
private class CreatedLink(
    val token: String,
    val url: String? = null,
)

internal suspend fun ApiClient.albumLinks(album: String): List<AlbumLink> = get("api/albums/$album/links")

/** Makes a link and answers with its address, which the server never tells again. */
internal suspend fun ApiClient.createAlbumLink(
    album: String,
    link: NewAlbumLink,
): String {
    val request =
        buildJsonObject {
            put("label", link.label)
            put("expiresAt", link.expiresAt?.let { Instant.ofEpochMilli(it).toString() })
            put("password", link.password)
            put("allowDownloads", link.allowDownloads)
            put("acceptsFuturePhotos", link.acceptsFuturePhotos)
        }
    val created = send<JsonObject, CreatedLink>("POST", "api/albums/$album/links", request)
    // Without a public address of its own the server is reached by others as it is from here.
    return created.url ?: url("s/${created.token}").toString()
}

internal suspend fun ApiClient.revokeAlbumLink(
    album: String,
    link: String,
): Unit = send("DELETE", "api/albums/$album/links/$link")
