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
