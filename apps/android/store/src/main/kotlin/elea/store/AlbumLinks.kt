package elea.store

import elea.core.ApiClient
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.encodeToJsonElement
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
    /** A server from before guests could add photos says nothing about it. */
    val access: LinkAccess = LinkAccess.VIEW,
    /**
     * Downloads are the originals, which also tell the place; else files without it. Links of a server from before the
     * choice always give the originals.
     */
    val originals: Boolean = true,
)

/** What a link is for. While the server lets no guests add photos, one that only adds shows nothing. */
@Serializable
public enum class LinkAccess {
    @SerialName("view")
    VIEW,

    @SerialName("viewAndAdd")
    VIEW_AND_ADD,

    /** Shows nothing of the album but its name. */
    @SerialName("add")
    ADD,
    ;

    public val shows: Boolean get() = this != ADD
    public val adds: Boolean get() = this != VIEW
}

/** What a new link is to be. Not a data class, whose text would show the password. */
public class NewAlbumLink(
    public val label: String?,
    /** Milliseconds since 1970; null for a link that does not expire. */
    public val expiresAt: Long?,
    public val password: String?,
    public val allowDownloads: Boolean,
    /** Guests can only add to an album filled by hand. */
    public val access: LinkAccess = LinkAccess.VIEW,
    /** Needed for a smart album: the user knows that the link goes on to show whatever matches it later. */
    public val acceptsFuturePhotos: Boolean = false,
    /** Null for a server below [LINK_FILES_SINCE], which refuses to hear of it. */
    public val originals: Boolean? = null,
)

/** What is to change about a link; the rest is null. Not a data class, whose text would show the password. */
public class AlbumLinkChange(
    public val label: Becomes<String>? = null,
    /** Milliseconds since 1970. */
    public val expiresAt: Becomes<Long>? = null,
    /** Whoever entered the one before is asked again. */
    public val password: Becomes<String>? = null,
    public val allowDownloads: Boolean? = null,
    public val access: LinkAccess? = null,
    /** Not for a server below [LINK_FILES_SINCE]. */
    public val originals: Boolean? = null,
) {
    public val isEmpty: Boolean
        get() = listOfNotNull(label, expiresAt, password, allowDownloads, access, originals).isEmpty()
}

/** The new [value] of something a link can also be without; null takes it away. */
public class Becomes<T : Any>(
    public val value: T?,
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
            put("access", Json.encodeToJsonElement(link.access))
            put("acceptsFuturePhotos", link.acceptsFuturePhotos)
            link.originals?.let { put("originals", it) }
        }
    val created = send<JsonObject, CreatedLink>("POST", "api/albums/$album/links", request)
    // Without a public address of its own the server is reached by others as it is from here.
    return created.url ?: url("s/${created.token}").toString()
}

internal suspend fun ApiClient.changeAlbumLink(
    album: String,
    link: String,
    change: AlbumLinkChange,
) {
    val request =
        buildJsonObject {
            change.label?.let { put("label", it.value) }
            change.expiresAt?.let { put("expiresAt", it.value?.let { at -> Instant.ofEpochMilli(at).toString() }) }
            change.password?.let { put("password", it.value) }
            change.allowDownloads?.let { put("allowDownloads", it) }
            change.access?.let { put("access", Json.encodeToJsonElement(it)) }
            change.originals?.let { put("originals", it) }
        }
    send<JsonObject, AlbumLink>("PATCH", "api/albums/$album/links/$link", request)
}

internal suspend fun ApiClient.revokeAlbumLink(
    album: String,
    link: String,
): Unit = send("DELETE", "api/albums/$album/links/$link")
