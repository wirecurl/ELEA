package elea.core

import kotlinx.serialization.Serializable

/** What a client needs to know about the server before anyone signs in: `GET api/server`. */
@Serializable
public data class ServerInfo(
    val version: String,
    val needsSetup: Boolean,
    val passkeys: Boolean,
    /**
     * What the server draws of an edit: from 1 on texture, clarity, haze and vignettes, from 2 on grain. One too old to
     * say is at 0.
     */
    val editing: Int = 0,
    /** By what the server narrows a search: from 1 on stars and keywords. One too old to say is at 0. */
    val searching: Int = 0,
    /** Whether the server copies photos and videos to pass on: from 1 on. One too old to say is at 0. */
    val copying: Int = 0,
    /** What links to albums can do: from 1 on give files without the place. One too old to say is at 0. */
    val linking: Int = 0,
    /** Whether the server finds the subjects of photos, which admins turn on. */
    val subjects: Boolean = false,
    /** Whether it finds their sky as well, for which it needs further models. */
    val sky: Boolean = false,
    /** Whether it tells the persons in them apart, for which it needs one of those. */
    val persons: Boolean = false,
)

/** The signed-in user: `GET api/me`. */
@Serializable
public data class Me(
    val id: String,
    val username: String,
    val name: String,
    val isAdmin: Boolean,
    val personalLibraryId: String,
)
