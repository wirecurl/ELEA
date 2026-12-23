package elea.backup

import elea.core.ApiException
import elea.core.ServerInfo
import elea.core.SessionState
import elea.media.MediaAccess
import elea.media.MediaIndex
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.hashed
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import okhttp3.HttpUrl
import java.io.IOException
import kotlin.time.Duration
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

/** The file on its way right now. */
public data class Transfer(
    val key: MediaKey,
    val kind: MediaKind,
    val name: String,
    val sent: Long,
    val size: Long,
)

/** Uploads what is left, one file after the other, until nothing is or something holds it. */
internal class Engine(
    private val record: Record,
    private val index: MediaIndex,
    private val copies: Copies,
    private val scanner: Scanner,
    private val session: Flow<SessionState>,
    private val settings: StateFlow<BackupSettings>,
    private val device: Flow<DeviceState>,
    private val now: () -> Long,
    private val mayReach: suspend (HttpUrl) -> Boolean,
    private val partSize: Long = Uploader.PART_SIZE,
    private val sleep: suspend (Duration) -> Unit = ::delay,
) {
    private val current = MutableStateFlow<Transfer?>(null)
    val transfer: StateFlow<Transfer?> = current.asStateFlow()
    private val busy = MutableStateFlow(false)
    val running: StateFlow<Boolean> = busy.asStateFlow()
    private val dealtWith = MutableStateFlow(0)

    /** Files the current run, or the last one, found on the server or brought there. */
    val done: StateFlow<Int> = dealtWith.asStateFlow()

    /** Works through the queue and returns what it waits for now, null when all is backed up or refused. */
    suspend fun run(): Waiting? {
        val isOn = settings.value.on
        val hasShares = record.left(Lane.SHARED).all > 0
        if (!isOn && !hasShares) return null
        val account = session.first() as? SessionState.SignedIn ?: return ended(Waiting.SIGNED_OUT)
        // The record has yet to be handed over to a new sign-in.
        if (record.device != account.device.id) return Waiting.TURN
        val access = index.access()
        if (!hasShares) settings.value.missing(access)?.let { return ended(it) }
        if (record.lastRun.quietMillis > now()) return Waiting.SERVER
        if (!mayReach(account.api.server)) return ended(Waiting.LOCAL_NETWORK)
        if (access.locations) record.redoStripped()
        dealtWith.value = 0
        busy.value = true
        return try {
            Run(account, access).drain()
        } catch (e: ServerAway) {
            away(e.retryAfter)
        } catch (_: SignedOut) {
            ended(Waiting.SIGNED_OUT)
        } finally {
            current.value = null
            busy.value = false
        }
    }

    private fun ended(waiting: Waiting?): Waiting? {
        val last = record.lastRun
        val ended = now()
        val succeeded = if (waiting == null && settings.value.on) ended else last.succeededMillis
        record.lastRun = LastRun(ended, succeeded)
        return waiting
    }

    private fun away(retryAfter: Duration?): Waiting {
        val last = record.lastRun
        val failures = last.failures + 1
        val quiet = retryAfter ?: Duration.ZERO
        val pause = maxOf(quiet, RUN_PAUSES[minOf(failures, RUN_PAUSES.size) - 1])
        val ended = now()
        record.lastRun =
            last.copy(
                endedMillis = ended,
                failures = failures,
                retryMillis = ended + pause.inWholeMilliseconds,
                quietMillis = ended + quiet.inWholeMilliseconds,
            )
        return Waiting.SERVER
    }

    /** The server does not answer, or wants to be left alone for a while. */
    private class ServerAway(
        val retryAfter: Duration? = null,
    ) : Exception()

    private class SignedOut : Exception()

    private class Checked(
        val sha256: String,
        val found: Found?,
    )

    private inner class Run(
        private val account: SessionState.SignedIn,
        private val access: MediaAccess,
    ) {
        private val uploader = Uploader(account.api, partSize)
        private val checked = mutableMapOf<Long, Checked>()
        private var lane = Lane.ALL

        /** Files in a row the server failed on while it was there. */
        private var stumbles = 0

        private var reported: BackupReport? = null

        suspend fun drain(): Waiting? {
            chooseLane()
            scan()
            report()
            return work().also { report() }
        }

        /** Tells the server how far the backup is, unless it knows. It also shows that this device still backs up. */
        private suspend fun report() {
            if (lane != Lane.ALL || !signedIn(session.first())) return
            val deleted = record.deletedCount()
            val report = BackupReport(record.left().all, record.failedCount() - deleted, deleted)
            if (report == reported) return
            try {
                val answer = account.api.send<BackupReport, BackupReported>("PUT", "api/devices/current/backup", report)
                reported = report
                record.redoDeleted(answer.deletedFilesForgottenAt)
            } catch (e: ApiException) {
                // Any other failure is told by the uploads, if there are any.
                leaveAlone(e)
            }
        }

        private suspend fun work(): Waiting? {
            while (true) {
                currentCoroutineContext().ensureActive()
                val missing = chooseLane()
                val signIn = session.first()
                // The guard stops a file for this, often before the refusal of the token that told of it gets here.
                if (signIn is SessionState.Expired) return ended(Waiting.SIGNED_OUT)
                if (!signedIn(signIn)) return ended(Waiting.TURN)
                scan()
                val left = record.left(lane)
                if (left.all == 0) return ended(missing.takeIf { settings.value.on })
                val state = device.first()
                val holds =
                    MediaKind.entries.filter { left.of(it) > 0 }.associateWith { settings.value.hold(state, it) }
                val allowed = holds.filterValues { it == null }.keys
                if (allowed.isEmpty()) return ended(holds.values.first())
                val row = record.next(allowed, 1, lane).firstOrNull()
                when {
                    row != null -> whileAllowed(row) { if (row.isShared) deliver(row) else handle(row, allowed) }
                    !rested(allowed) -> return ended(Waiting.SERVER)
                }
            }
        }

        /** Leaves only what other apps shared when the backup is off, or lacks the access that is returned. */
        private fun chooseLane(): Waiting? {
            val missing = settings.value.missing(access)
            lane = if (settings.value.on && missing == null) Lane.ALL else Lane.SHARED
            return missing
        }

        /** Without the backup, or access to what it takes, nobody needs to know what is new. */
        private fun scan() = lane == Lane.ALL && scanner.scan(settings.value)

        private fun signedIn(state: SessionState) = (state as? SessionState.SignedIn)?.device?.id == account.device.id

        /** Sits out a short rest that all the files left are taking. */
        private suspend fun rested(kinds: Set<MediaKind>): Boolean {
            val rest = (record.nextDueMillis(kinds, lane) ?: return true) - now()
            if (rest > SHORT_REST.inWholeMilliseconds) return false
            sleep(rest.milliseconds)
            return true
        }

        private suspend fun handle(
            row: FileRow,
            kinds: Set<MediaKind>,
        ) {
            val known = checked[row.rowId]
            if (row.sha256 == null || known?.sha256 != row.sha256) {
                check(kinds)
            } else {
                upload(row, row.sha256, known.found)
            }
        }

        /** Hashes the next files and asks the server about them together, few enough that the first need not wait long. */
        private suspend fun check(kinds: Set<MediaKind>) {
            val batch = mutableListOf<FileRow>()
            var read = 0L
            for (row in record.next(kinds, BATCH, lane).filterNot { it.isShared }) {
                if (batch.isNotEmpty() && read >= BATCH_BYTES) break
                val hashed = if (row.sha256 == null) hash(row) ?: continue else row
                if (row.sha256 == null) read += hashed.bytes
                batch += hashed
            }
            if (batch.isEmpty()) return
            val items = batch.map { UploadCheckItem(it.localId, it.kind.original, it.sha256.orEmpty()) }
            val answers = asking { uploader.check(items) }
            batch.zip(answers).forEach { (row, answer) ->
                when {
                    answer.found == Found.BYTES -> {
                        record.uploaded(row, assetId = null, stripped = !access.locations)
                        dealtWith.value++
                    }

                    answer.deleted && !record.isWanted(row) -> {
                        record.failed(row, DELETED)
                    }

                    else -> {
                        checked[row.rowId] = Checked(row.sha256.orEmpty(), answer.found)
                    }
                }
            }
        }

        private suspend fun hash(row: FileRow): FileRow? {
            val context = currentCoroutineContext()
            val started = now()
            val hashed =
                try {
                    index.open(row.key, row.kind, access.locations).use { file ->
                        file.hashed { context.ensureActive() }
                    }
                } catch (_: IOException) {
                    unreadable(row)
                    return null
                }
            record.hashed(row, hashed, started, access.locations)
            return row.copy(sha256 = hashed.sha256, bytes = hashed.size)
        }

        private suspend fun upload(
            row: FileRow,
            sha256: String,
            found: Found?,
        ) {
            val file =
                try {
                    CheckedFile(index.open(row.key, row.kind, access.locations), row.bytes, sha256)
                } catch (_: IOException) {
                    unreadable(row)
                    return
                }
            val assetId =
                try {
                    file.use {
                        uploader.upload(facts(row, found), it, resume(row), { sent -> show(row, sent) }, ::first)
                    }
                } catch (e: ApiException) {
                    failed(row, e)
                    return
                }
            stumbles = 0
            if (assetId != null) {
                record.uploaded(row, assetId, stripped = !access.locations)
                record.lastRun = LastRun(record.lastRun.endedMillis, now())
                dealtWith.value++
            }
        }

        /**
         * Brings the copy of a shared file to the server and from there to where the user wanted it, going on where it
         * was interrupted.
         */
        private suspend fun deliver(row: FileRow) {
            val share = record.share(row) ?: return record.forget(row.localId)
            try {
                val assetId = share.assetId ?: send(row, share.target) ?: return
                settle(assetId, share.target)
            } catch (e: ApiException) {
                failed(row, e)
                return
            }
            stumbles = 0
            record.forget(row.localId)
            copies.delete(row.localId)
            dealtWith.value++
        }

        /** Returns the asset, or null when something else goes first or the copy is no longer what it was. */
        private suspend fun send(
            row: FileRow,
            target: ShareTarget,
        ): String? {
            val file =
                try {
                    CheckedFile(copies.open(row.localId), row.bytes, row.sha256.orEmpty())
                } catch (_: IOException) {
                    unreadable(row)
                    return null
                }
            val facts =
                FileFacts(
                    role = row.kind.original,
                    localId = row.localId,
                    name = row.name,
                    createdMillis = row.createdMillis,
                    cameraPhoto = null,
                    library = if (target.toShared) SHARED_LIBRARY else PERSONAL_LIBRARY,
                )
            return file
                .use { uploader.upload(facts, it, resume(row), { sent -> show(row, sent) }, ::first) }
                ?.also { record.arrived(row, it) }
        }

        /** Puts the asset where a new one is already, for the server may have had the file elsewhere before. */
        private suspend fun settle(
            assetId: String,
            target: ShareTarget,
        ) {
            val asset = listOf(assetId)
            if (target.toShared) account.api.tell("POST", "api/assets/move", AssetMove(SHARED_LIBRARY, asset))
            for (album in target.albums) {
                if (album.newName != null) {
                    command(AlbumCommand.Create(album.id, album.newName), setOf("album_exists"))
                }
                // The user may have deleted either meanwhile, which settles it.
                command(
                    AlbumCommand.Add(album.id, asset),
                    setOf("album_not_found", "assets_not_found", "asset_trashed"),
                )
            }
        }

        /** Refusals for one of the reasons [settledBy] leave nothing to do. */
        @OptIn(ExperimentalUuidApi::class)
        private suspend fun command(
            command: AlbumCommand,
            settledBy: Set<String>,
        ) {
            try {
                // Applying one twice changes nothing, so a retry may have an id of its own.
                val request = CommandRequest(Uuid.generateV7().toString(), command)
                account.api.send<CommandRequest, CommandResult>("POST", "api/commands", request)
            } catch (e: ApiException.Refused) {
                if (e.code !in settledBy) throw e
            }
        }

        /**
         * A file whose local id the server knows with other bytes was edited since, unless the bytes it has are only
         * the ones without the position. Without a known asset an edit must go up as an original: the server shows no
         * asset that has nothing but an edit.
         */
        private fun facts(
            row: FileRow,
            found: Found?,
        ) = FileFacts(
            role = if (found == Found.KEY && !row.stripped) row.kind.edited else row.kind.original,
            localId = row.localId,
            name = row.name,
            createdMillis = row.createdMillis,
            cameraPhoto = cameraPhoto(row.folder),
        )

        private fun resume(row: FileRow) =
            object : Uploader.Resume {
                override var uploadId = row.uploadId
                    set(value) {
                        field = value
                        record.begun(row, value)
                    }
            }

        private fun show(
            row: FileRow,
            sent: Long,
        ) {
            current.value = Transfer(row.key, row.kind, row.name, sent, row.bytes)
        }

        /** Between two parts of a large file: whether it is still the one to go on with. */
        private suspend fun first(): Boolean {
            if (!scan()) return true
            val key = current.value?.key
            return record
                .next(MediaKind.entries.toSet(), 1, lane)
                .firstOrNull()
                ?.key
                .let { it == null || it == key }
        }

        /** A file that is gone leaves the queue; one that cannot be read or keeps changing is tried again later. */
        private fun unreadable(row: FileRow) {
            // Nothing but this app changes a copy.
            if (row.isShared) return record.failed(row, UNREADABLE)
            val volume = index.volumes().find { it.name == row.key.volume }
            if (volume != null && row.key.id !in index.ids(volume, settings.value.folders)) {
                record.gone(row)
            } else {
                record.outdated(row)
                rest(row)
            }
        }

        private fun rest(row: FileRow) =
            record.defer(row, now() + FILE_PAUSES[minOf(row.attempts, FILE_PAUSES.size - 1)].inWholeMilliseconds)

        private suspend fun failed(
            row: FileRow,
            failure: ApiException,
        ) {
            when {
                failure.fileChanged -> {
                    unreadable(row)
                }

                failure.lasting -> {
                    record.failed(row, (failure as? ApiException.Refused)?.code ?: "http_${failure.status}")
                }

                else -> {
                    settle(failure)
                    // The server is there, so it is this file it failed on.
                    rest(row)
                    if (++stumbles == MAX_STUMBLES) throw ServerAway()
                }
            }
        }

        /** Asks the server something that is not about a single file. */
        private suspend fun <T> asking(request: suspend () -> T): T {
            repeat(MAX_STUMBLES) {
                try {
                    return request()
                } catch (e: ApiException) {
                    settle(e)
                }
            }
            throw ServerAway()
        }

        /** Returns once the server is there and lets this device in; after a moment's interruption, it waits for it. */
        private suspend fun settle(failure: ApiException) {
            when {
                // A proxy may answer 401 too, which says nothing about the sign-in.
                failure is ApiException.Refused && failure.code == "unauthenticated" -> throw SignedOut()

                else -> leaveAlone(failure)
            }
            for (pause in SERVER_PAUSES) {
                if (answers()) return
                sleep(pause)
            }
            if (!answers()) throw ServerAway()
        }

        private fun leaveAlone(failure: ApiException) {
            if (failure.status in AWAY) throw ServerAway((failure as? ApiException.Refused)?.retryAfter)
        }

        private suspend fun answers(): Boolean =
            try {
                account.api.get<ServerInfo>("api/server")
                true
            } catch (_: ApiException) {
                false
            }

        /**
         * Runs [block], and gives it up once [row] is no longer to go up as this account. A connection may outlive the
         * change that forbids it: through a VPN it goes on over mobile data when the Wi-Fi is gone.
         */
        private suspend fun whileAllowed(
            row: FileRow,
            block: suspend () -> Unit,
        ) = coroutineScope {
            val work = launch { block() }
            val guard =
                launch {
                    combine(settings, device, session) { settings, device, session ->
                        !(settings.on || row.isShared) || settings.hold(device, row.kind) != null || !signedIn(session)
                    }.first { it }
                    work.cancel()
                }
            work.join()
            guard.cancel()
        }
    }

    private companion object {
        const val BATCH = 50
        const val BATCH_BYTES = 64L * 1024 * 1024
        const val MAX_STUMBLES = 3
        const val PERSONAL_LIBRARY = "personal"
        const val SHARED_LIBRARY = "shared"

        /** Too many requests, and no space left on its disk. */
        val AWAY = setOf(429, 507)
        val SHORT_REST = 1.minutes
        val SERVER_PAUSES = listOf(5.seconds, 20.seconds)
        val FILE_PAUSES = listOf(10.seconds, 1.minutes, 10.minutes, 1.hours, 6.hours)
        val RUN_PAUSES = listOf(1.minutes, 5.minutes, 15.minutes, 1.hours)
    }
}

/** The reason given for a shared file whose copy is lost or damaged. */
internal const val UNREADABLE = "unreadable"

/** A refusal that sending the same file again would only repeat. */
internal val ApiException.lasting: Boolean
    get() =
        when (this) {
            is ApiException.Refused -> status in 400..499 && status !in PASSING && code !in PASSING_CODES

            // A proxy with a limit of its own; any other foreign answer means that this is not the server.
            is ApiException.Unexpected -> status == PAYLOAD_TOO_LARGE

            is ApiException.Unreachable -> false
        }

private val PASSING = setOf(401, 408, 425, 429)
private const val PAYLOAD_TOO_LARGE = 413

/** What the resumable upload answers when it was interrupted; asking it where it stands gets it going again. */
private val PASSING_CODES =
    setOf("upload_superseded", "upload_not_found", "upload_offset_mismatch", "invalid_request")

internal val MediaKind.original: Role
    get() =
        when (this) {
            MediaKind.PHOTO -> Role.PHOTO
            MediaKind.VIDEO -> Role.VIDEO
        }

internal val MediaKind.edited: Role
    get() =
        when (this) {
            MediaKind.PHOTO -> Role.EDITED_PHOTO
            MediaKind.VIDEO -> Role.EDITED_VIDEO
        }
