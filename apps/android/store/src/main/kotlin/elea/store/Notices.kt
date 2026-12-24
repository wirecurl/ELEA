package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.Serializable

internal const val NOTICES = "api/me/notices"
internal const val NOTICE_SETTINGS = "api/me/notice-settings"

/** Notices per request; most users have a handful. */
private const val PAGE = 100

/** How many photos stand for those of a notice. */
private const val PREVIEWS = 4

/** Others put photos in the trash that the user had added to the shared library. */
public data class Notice(
    val id: String,
    /** The names of who did, the latest first. */
    val trashedBy: List<String>,
    /** When a photo last joined it, in milliseconds since 1970. */
    val updatedAt: Long,
    val isSeen: Boolean,
    /** The keys of those still in the trash. */
    val inTrash: List<Long>,
    /** How many were deleted for good since. */
    val deleted: Int,
    /** A few of those in the trash. */
    val previews: List<Cover>,
) {
    /** How many photos it tells of; one that was restored is no longer among them. */
    val count: Int get() = inTrash.size + deleted
}

/** Somebody shared an album with the user. */
public data class AlbumNotice(
    val id: String,
    /** The id of the album. */
    val album: String,
    val name: String,
    /** The name of who shared it. */
    val owner: String,
    /** Whether the user may add photos to it. */
    val canAdd: Boolean,
    /** Milliseconds since 1970. */
    val createdAt: Long,
    val isSeen: Boolean,
)

/** Files of guests wait for the user, or will soon be deleted because nobody decided about them. */
public data class GuestNotice(
    val id: String,
    /** How many files it is about. */
    val count: Int,
    /** Who sent the last of them, as they call themselves. */
    val guest: String,
    /** Whether other guests sent some of them too. */
    val others: Boolean,
    /** The name of the album they are for; null when it is gone. */
    val album: String?,
    /** When the first of them is deleted if that is soon, in milliseconds since 1970 as [updatedAt]. */
    val expiresAt: Long?,
    val updatedAt: Long,
    val isSeen: Boolean,
)

/** The user's notices, the newest first. */
public data class Notices(
    val entries: List<Notice>,
    /** Whether the user is told of photos in the trash. */
    val enabled: Boolean,
    val albums: List<AlbumNotice> = emptyList(),
    val guests: List<GuestNotice> = emptyList(),
) {
    /** How many ask for attention. */
    val unseen: Int
        get() = entries.count { !it.isSeen } + albums.count { !it.isSeen } + guests.count { !it.isSeen }
}

@Serializable
internal class NoticeSettings(
    val trashed: Boolean,
)

@Serializable
private class NoticePage(
    val notices: List<Entry>,
    /** The same on every page; missing from a server that shares no albums yet. */
    val albums: List<AlbumEntry> = emptyList(),
    /** As are these, from one that takes nothing of guests. */
    val guests: List<GuestEntry> = emptyList(),
    val hasMore: Boolean,
) {
    @Serializable
    class AlbumEntry(
        val id: String,
        val albumId: String,
        val name: String,
        val owner: User,
        val role: String,
        @Serializable(InstantText::class) val createdAt: Long,
        val seenAt: String? = null,
    )

    @Serializable
    class GuestEntry(
        val id: String,
        val count: Int,
        val guestName: String,
        val others: Boolean,
        val album: String? = null,
        @Serializable(InstantText::class) val expiresAt: Long? = null,
        @Serializable(InstantText::class) val updatedAt: Long,
        val seenAt: String? = null,
    )

    @Serializable
    class Entry(
        val id: String,
        val trashedBy: List<User>,
        @Serializable(InstantText::class) val updatedAt: Long,
        val seenAt: String? = null,
        val deleted: Int,
        val assetIds: List<String>,
        val previews: List<Preview>,
    )

    @Serializable
    class Preview(
        val id: String,
    )
}

/** What the server tells a user beside the sync, as it told it last. */
internal class Inbox(
    private val api: ApiClient,
) {
    data class Content(
        val invitations: List<LibraryInvitation>,
        val notices: List<Told>,
        val noticesEnabled: Boolean,
        val albums: List<AlbumNotice>,
        val guests: List<GuestNotice>,
    )

    /** A notice as the server tells it, whose assets may have been restored on this phone since. */
    data class Told(
        val id: String,
        val trashedBy: List<String>,
        val updatedAt: Long,
        val isSeen: Boolean,
        val deleted: Int,
        /** Those in the trash, the ones to show first. */
        val assetIds: List<String>,
    )

    /** What was fetched, and how many changes the user had made when that began. */
    class Fetched(
        val content: Content,
        val changes: Int,
    )

    private val mutableContent = MutableStateFlow<Content?>(null)
    private var changes = 0

    /** Null before the server told. */
    val content: StateFlow<Content?> = mutableContent.asStateFlow()

    /**
     * Asks the server; [keep] keeps the answer. That is for after the sync that follows, so that no notice tells of a
     * photo the store does not show in the trash yet. Null when the server answers the sync but not this.
     */
    suspend fun fetch(): Fetched? {
        val began = synchronized(this) { changes }
        return try {
            coroutineScope {
                val invitations = async { api.get<List<LibraryInvitation>>("api/libraries/shared/invitations") }
                val settings = async { api.get<NoticeSettings>(NOTICE_SETTINGS) }
                val (notices, last) = notices()
                val albums = last.albums.map(::told)
                val guests = last.guests.map(::told)
                Fetched(Content(invitations.await(), notices, settings.await().trashed, albums, guests), began)
            }
        } catch (e: ApiException) {
            if (e is ApiException.Unreachable || (e is ApiException.Refused && e.code == "unauthenticated")) throw e
            null
        }
    }

    /** Reads every page, the last of which has the other notices too. One that moved up meanwhile is told of once. */
    private suspend fun notices(): Pair<List<Told>, NoticePage> {
        val notices = LinkedHashMap<String, Told>()
        var offset = 0
        while (true) {
            val page: NoticePage = api.get(NOTICES, mapOf("offset" to "$offset", "limit" to "$PAGE"))
            page.notices.forEach {
                notices.putIfAbsent(
                    it.id,
                    Told(
                        id = it.id,
                        trashedBy = it.trashedBy.map(User::name),
                        updatedAt = it.updatedAt,
                        isSeen = it.seenAt != null,
                        deleted = it.deleted,
                        assetIds = (it.previews.map(NoticePage.Preview::id) + it.assetIds).distinct(),
                    ),
                )
            }
            if (!page.hasMore || page.notices.isEmpty()) return notices.values.toList() to page
            offset += PAGE
        }
    }

    private fun told(notice: NoticePage.AlbumEntry) =
        AlbumNotice(
            id = notice.id,
            album = notice.albumId,
            name = notice.name,
            owner = notice.owner.name,
            canAdd = notice.role == AlbumRole.CONTRIBUTOR.text,
            createdAt = notice.createdAt,
            isSeen = notice.seenAt != null,
        )

    private fun told(notice: NoticePage.GuestEntry) =
        GuestNotice(
            id = notice.id,
            count = notice.count,
            guest = notice.guestName,
            others = notice.others,
            album = notice.album,
            expiresAt = notice.expiresAt,
            updatedAt = notice.updatedAt,
            isSeen = notice.seenAt != null,
        )

    /** Keeps what was fetched, unless the user changed something since: it may be from before that. */
    fun keep(fetched: Fetched): Unit =
        synchronized(this) {
            if (fetched.changes == changes) mutableContent.value = fetched.content
        }

    /** What the server did for the user, without waiting for it to tell. */
    fun change(change: Content.() -> Content): Unit =
        synchronized(this) {
            changes += 1
            mutableContent.value = mutableContent.value?.change()
        }
}

/** The notices of [content] with what the store knows of their photos, without those that have nothing left to tell. */
internal fun readNotices(
    connection: SQLiteConnection,
    content: Inbox.Content,
): Notices {
    val entries =
        content.notices.map { told ->
            val covers =
                connection.query(
                    """
                    SELECT a.key, a.thumbhash FROM json_each(?) j JOIN assets a ON a.id = j.value
                    WHERE a.trashed = 1 ORDER BY j.key
                    """,
                    jsonOf(told.assetIds),
                ) { Cover(it.getLong(0), if (it.isNull(1)) null else it.getBlob(1)) }
            Notice(
                id = told.id,
                trashedBy = told.trashedBy,
                updatedAt = told.updatedAt,
                isSeen = told.isSeen,
                inTrash = covers.map(Cover::key),
                deleted = told.deleted,
                previews = covers.take(PREVIEWS),
            )
        }
    return Notices(entries.filter { it.count > 0 }, content.noticesEnabled, content.albums, content.guests)
}
