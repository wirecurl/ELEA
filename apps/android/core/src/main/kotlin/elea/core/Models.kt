package elea.core

import kotlinx.serialization.Serializable

/** What a client needs to know about the server before anyone signs in: `GET api/server`. */
@Serializable
public data class ServerInfo(
    val version: String,
    val needsSetup: Boolean,
    val passkeys: Boolean,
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
