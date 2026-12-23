package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Whom an album is shared with, as everybody in it sees. */
@Serializable
public data class AlbumSharing(
    val owner: User,
    /** By name. */
    val members: List<AlbumMember>,
    /** Whether members may save the files of photos that are not in their libraries, with the place they were taken. */
    val allowDownloads: Boolean,
)

/** Someone an album is shared with. */
@Serializable
public data class AlbumMember(
    val user: User,
    private val role: String,
    /** How many photos they added, which go with them. */
    val assetCount: Int,
) {
    val canAdd: Boolean get() = role == AlbumRole.CONTRIBUTOR.text
}

/**
 * Whom the user's albums are shared with. All of it is up to the server, now: nobody should believe an album is shared
 * no longer while that waits for a connection. So everything here fails with an [ApiException] without one.
 */
public class AlbumMembers internal constructor(
    private val api: ApiClient,
    private val requests: Requests,
    private val userId: String,
) {
    public suspend fun of(album: String): AlbumSharing =
        requests.answered { api.get<AlbumSharing>("api/albums/$album/sharing") }

    /**
     * Shares the user's [album] with [person], or changes whether they [canAdd]. To share a smart one with somebody new
     * the user has to have accepted that it goes on to show them whatever matches it later.
     */
    public suspend fun put(
        album: String,
        person: String,
        canAdd: Boolean,
        acceptsFuturePhotos: Boolean = false,
    ): AlbumSharing =
        requests.change {
            val role = if (canAdd) AlbumRole.CONTRIBUTOR else AlbumRole.VIEWER
            val body =
                buildJsonObject {
                    put("role", role.text)
                    put("acceptsFuturePhotos", acceptsFuturePhotos)
                }
            api.send<JsonObject, AlbumSharing>("PUT", "api/albums/$album/members/$person", body)
        }

    /** Ends sharing the [album] with [person], whose photos leave it. */
    public suspend fun remove(
        album: String,
        person: String,
    ): Unit = requests.change { api.send("DELETE", "api/albums/$album/members/$person") }

    /** Leaves an [album] somebody shares with the user; what the user added leaves it as well. */
    public suspend fun leave(album: String): Unit = remove(album, userId)

    public suspend fun allowDownloads(
        album: String,
        allow: Boolean,
    ): AlbumSharing =
        requests.change {
            val body = buildJsonObject { put("allowDownloads", allow) }
            api.send<JsonObject, AlbumSharing>("PUT", "api/albums/$album/sharing", body)
        }

    /**
     * Whether the smart [album] leaves people or places out. Whoever looks at such an album could tell who or what is
     * missing, so the server shares none.
     */
    public suspend fun leavesOut(album: String): Boolean =
        requests.answered { api.get<Criteria>("api/albums/$album/criteria").rule.leavesOut }

    @Serializable
    private class Criteria(
        val rule: Rule,
    )

    @Serializable
    private class Rule(
        val withoutPeople: JsonArray = JsonArray(emptyList()),
        val withoutPlaces: JsonArray = JsonArray(emptyList()),
    ) {
        val leavesOut: Boolean get() = withoutPeople.isNotEmpty() || withoutPlaces.isNotEmpty()
    }
}
