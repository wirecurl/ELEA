package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import java.time.LocalDate
import kotlin.time.Duration.Companion.seconds

/** Someone with an account on the server. */
@Serializable
public data class Person(
    val id: String,
    val name: String,
)

/** The library the household shares. */
public data class SharedLibrary(
    val id: String,
    val name: String,
    /** In the order they joined. */
    val members: List<Person>,
)

/** An invitation into the shared library that [user] has not answered yet. */
@Serializable
public data class LibraryInvitation(
    val id: String,
    val user: Person,
    val invitedBy: Person,
    /** Milliseconds since 1970. */
    @Serializable(InstantText::class) val createdAt: Long,
)

/** What someone who leaves the shared library keeps of it in their own. */
public enum class Keep(
    internal val text: String,
) {
    EVERYTHING("everything"),

    /** Only what they added themselves. */
    MINE("mine"),
}

/** New photos of the user that match go into the shared library on their own. */
@Serializable
public data class ContributionRule(
    /** Only photos taken with a camera, not screenshots or what others sent. */
    val cameraOnly: Boolean,
    /** Only photos taken on or after this day, where they were taken. */
    @Serializable(DayText::class) val startDate: LocalDate? = null,
)

/**
 * The people the user shares with, and what the server tells of them. Who is a member comes with the sync and is known
 * offline too; all else is fetched with every sync, kept in memory, and changes only while the server answers.
 */
public class Household internal constructor(
    private val api: ApiClient,
    private val scope: CoroutineScope,
    private val requests: Requests,
    private val database: Database,
    /** Emits whenever something in the store may have changed. */
    private val revision: Flow<Long>,
) {
    /** What the household needs of its library to ask the server. */
    internal interface Requests {
        /** What [ask] gets, noticing when the device was signed out. */
        suspend fun <T> answered(ask: suspend () -> T): T

        suspend fun refresh()
    }

    internal val inbox = Inbox(api)

    /** The shared library while the user is a member of it. */
    public val sharedLibrary: Flow<SharedLibrary?> =
        revision.map { database.look(::readSharedLibrary) }.distinctUntilChanged().flowOn(Dispatchers.IO)

    /**
     * The invitations the user got and, as a member, those that anyone got, the oldest first; null before the server
     * told.
     */
    public val invitations: Flow<List<LibraryInvitation>?> =
        inbox.content.map { it?.invitations }.distinctUntilChanged()

    /** The user's notices about photos that are still gone; null before the server told. */
    public val notices: Flow<Notices?> =
        inbox.content
            .combine(revision) { content, _ -> content?.let { database.look { store -> readNotices(store, it) } } }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /** What the notice [id] tells of that is still in the trash, and again whenever that may have changed. */
    public fun trashOf(id: String): Flow<Timeline> =
        inbox.content
            .combine(revision) { content, _ ->
                val ids =
                    content
                        ?.notices
                        ?.firstOrNull { it.id == id }
                        ?.assetIds
                        .orEmpty()
                database.scan { readTimeline(it, TimelineView.TRASH, among = ids) }
            }.flowOn(Dispatchers.IO)

    /** Makes the shared library; fails with an [ApiException], as all that follows. */
    public suspend fun create(name: String): Unit = change { name("POST", name) }

    public suspend fun rename(name: String): Unit = change { name("PATCH", name) }

    private suspend fun name(
        method: String,
        name: String,
    ) {
        api.send<JsonObject, SyncPage.Library>(method, SHARED, buildJsonObject { put("name", name) })
    }

    /** Leaves the shared library, which ends when its last member does. */
    public suspend fun leave(keep: Keep): Unit =
        change { api.tell("POST", "$SHARED/leave", buildJsonObject { put("keep", keep.text) }) }

    public suspend fun accept(invitation: String): Unit =
        change {
            api.send<JsonObject, SyncPage.Library>("POST", "$INVITATIONS/$invitation/accept", buildJsonObject { })
            inbox.change { copy(invitations = invitations.filterNot { it.id == invitation }) }
        }

    public suspend fun decline(invitation: String): Unit =
        change {
            api.send("POST", "$INVITATIONS/$invitation/decline")
            inbox.change { copy(invitations = invitations.filterNot { it.id == invitation }) }
        }

    /** Invites the person with the id [person]. Nobody can take that back; they can decline. */
    public suspend fun invite(person: String): Unit =
        change {
            val made: LibraryInvitation = api.send("POST", INVITATIONS, buildJsonObject { put("userId", person) })
            inbox.change { copy(invitations = invitations + made) }
        }

    /** Everyone with an account that is in use, by name. */
    public suspend fun people(): List<Person> = requests.answered { api.get("api/users") }

    public suspend fun contributionRules(): List<ContributionRule> =
        requests.answered { api.get<ContributionRules>(RULES).rules }

    /** Replaces the rules, of which there are at most [MOST_RULES]; they are for photos that arrive from now on. */
    public suspend fun setContributionRules(rules: List<ContributionRule>): Unit =
        requests.answered {
            val body =
                buildJsonObject {
                    putJsonArray("rules") {
                        rules.forEach {
                            addJsonObject {
                                put("cameraOnly", it.cameraOnly)
                                put("startDate", it.startDate?.toString())
                            }
                        }
                    }
                }
            api.send<JsonObject, ContributionRules>("PUT", RULES, body)
        }

    /** Marks the notice [id] as seen, for all the user's devices. */
    public suspend fun markSeen(id: String): Unit =
        change {
            api.tell("POST", "$NOTICES/seen", buildJsonObject { putJsonArray("noticeIds") { add(id) } })
            inbox.change { copy(notices = notices.map { if (it.id == id) it.copy(isSeen = true) else it }) }
        }

    /** Whether the user gets notices, on all their devices. Turning them off marks all as seen. */
    public suspend fun setNoticesEnabled(enabled: Boolean): Unit =
        change {
            api.send<JsonObject, NoticeSettings>("PUT", NOTICE_SETTINGS, buildJsonObject { put("trashed", enabled) })
            inbox.change {
                copy(
                    noticesEnabled = enabled,
                    notices = if (enabled) notices else notices.map { it.copy(isSeen = true) },
                )
            }
        }

    /** Has the server make a change and waits, but not for long, until the phone knows what came of it. */
    private suspend fun change(ask: suspend () -> Unit) {
        try {
            requests.answered(ask)
        } catch (e: ApiException.Refused) {
            // Things are not as the user saw them.
            scope.launch { requests.refresh() }
            throw e
        }
        withTimeoutOrNull(LONGEST_REFRESH) { scope.launch { requests.refresh() }.join() }
    }

    @Serializable
    private class ContributionRules(
        val rules: List<ContributionRule>,
    )

    public companion object {
        public const val MOST_RULES: Int = 16
        private const val RULES = "api/me/contribution-rules"
        private const val SHARED = "api/libraries/shared"
        private const val INVITATIONS = "$SHARED/invitations"
        private val LONGEST_REFRESH = 5.seconds
    }
}

private fun readSharedLibrary(connection: SQLiteConnection): SharedLibrary? =
    connection
        .query("SELECT id, ifnull(name, '') FROM libraries WHERE kind = 'shared'") { library ->
            val id = library.getText(0)
            val members =
                connection.query(
                    """
                    SELECT u.id, u.name FROM library_members m JOIN users u ON u.id = m.user_id
                    WHERE m.library_id = ? ORDER BY m.position
                    """,
                    id,
                ) { Person(it.getText(0), it.getText(1)) }
            SharedLibrary(id, library.getText(1), members)
        }.firstOrNull()
