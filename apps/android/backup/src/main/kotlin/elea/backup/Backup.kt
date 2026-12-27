package elea.backup

import android.content.Context
import android.database.SQLException
import android.util.Log
import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import elea.core.SessionState
import elea.media.CAMERA_FOLDER
import elea.media.FileHash
import elea.media.Folder
import elea.media.MediaAccess
import elea.media.MediaIndex
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.MediaStoreIndex
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl
import java.io.IOException
import java.io.InputStream
import kotlin.coroutines.CoroutineContext
import kotlin.time.Duration

/** The backup as a screen shows it. */
public data class BackupStatus(
    val photosLeft: Int,
    val videosLeft: Int,
    val bytesLeft: Long,
    /** How many of the files left other apps handed over. */
    val sharedLeft: Int,
    val photosBackedUp: Int,
    val videosBackedUp: Int,
    val failed: Int,
    /** How many of the [failed] are left out only because the user deleted them for good on the server. */
    val deleted: Int,
    val running: Boolean,
    val transfer: Transfer?,
    /** Why files are left and none is on its way. */
    val waiting: Waiting?,
    /** When the server is asked again, if that is what it waits for. */
    val retryMillis: Long,
    val lastRunMillis: Long?,
    /** When the server last had everything or took a file. */
    val lastSuccessMillis: Long?,
    val access: MediaAccess,
)

/** Android's side of waking the app. */
internal interface Jobs {
    /** Whether Android was asked for [wake]'s occasion under the same conditions, be its job waiting or running. */
    fun knows(wake: Wake): Boolean

    /** Asks for [wake] in place of an earlier one for its occasion. */
    fun schedule(wake: Wake)

    fun cancel(occasion: Occasion)

    /** Starts a long transfer the user sees, which works only while the app is on the screen. */
    fun transfer(conditions: Conditions)

    fun cancelTransfer()
}

/** Tells the user, outside the app, that the backup needs them; null takes that back. */
internal fun interface Notice {
    fun show(waiting: Waiting?)
}

/**
 * The backup of this phone. One instance serves the whole process, screens and jobs alike; [Companion.create] makes it
 * and [BackupHost] tells the jobs where it is.
 */
public class Backup internal constructor(
    private val record: Record,
    private val index: MediaIndex,
    private val copies: Copies,
    device: Flow<DeviceState>,
    state: Flow<SessionState>,
    private val jobs: Jobs,
    private val notice: Notice,
    private val scope: CoroutineScope,
    private val io: CoroutineContext = Dispatchers.IO,
    private val now: () -> Long = System::currentTimeMillis,
    mayReach: suspend (HttpUrl) -> Boolean = { true },
) {
    /** What is stored about the sign-in is read when the process starts; until then everything waits. */
    private val session = state.filter { it != SessionState.Starting }

    private val chosen = MutableStateFlow(record.settings)
    private val scanner = Scanner(index, record)
    private val engine = Engine(record, index, copies, scanner, session, chosen, device, now, mayReach)
    private val run = SharedRun(scope) { withContext(io) { engine.run() } }

    /** Held while the record changes hands or Android is asked for jobs. */
    private val control = Mutex()
    private val active = mutableSetOf<Occasion>()

    /**
     * Whether this process asked for the job that waits for new media. One whose process was killed while it ran stays
     * with Android, ready and never started again.
     */
    private var listening = false

    /** What the app may read can change behind its back, so it is looked at anew whenever the app comes up. */
    private val access = MutableStateFlow(index.access())

    public val settings: StateFlow<BackupSettings> = chosen.asStateFlow()

    /** Counts up whenever [file], [hashes] or [failed] may answer differently. */
    public val revision: StateFlow<Long> = record.revision

    public val status: Flow<BackupStatus> =
        combine(
            combine(record.revision, engine.running, engine.transfer, ::Triple),
            chosen,
            device,
            session,
            access,
        ) { (_, running, transfer), settings, device, session, access ->
            val last = record.lastRun
            val lane = settings.lane(settings.missing(access))
            val left = record.left(lane)
            val backedUp = record.backedUp()
            val due = record.nextDueMillis(ALL, lane)
            BackupStatus(
                photosLeft = left.photos,
                videosLeft = left.videos,
                bytesLeft = record.leftBytes(lane),
                sharedLeft = record.left(Lane.SHARED).all,
                photosBackedUp = backedUp.photos,
                videosBackedUp = backedUp.videos,
                failed = record.failedCount(),
                deleted = record.deletedCount(),
                running = running,
                transfer = transfer,
                waiting =
                    when {
                        running || (!settings.on && left.all == 0) -> {
                            null
                        }

                        session !is SessionState.SignedIn -> {
                            Waiting.SIGNED_OUT
                        }

                        else -> {
                            settings.missing(access).takeIf { settings.on }
                                ?: Waiting.LOCAL_NETWORK.takeIf { !mayReach(session.api.server) }
                                ?: idle(settings, device, left, resting = last.rest(due, now()))
                        }
                    },
                retryMillis = maxOf(last.retryMillis, last.quietMillis, due ?: 0),
                lastRunMillis = last.endedMillis,
                lastSuccessMillis = last.succeededMillis,
                access = access,
            )
        }.conflate().distinctUntilChanged().flowOn(io)

    public val failed: Flow<List<FailedFile>> =
        record.revision
            .map { record.failed() }
            .conflate()
            .distinctUntilChanged()
            .flowOn(io)

    /** Copies the app died over, or that nobody sent on their way. */
    private val swept = scope.launch(io) { copies.keepOnly(record.sharedIds()) }

    init {
        scope.launch(io) {
            session.collect { state -> control.withLock { if (handOver(state)) catchUp() } }
        }
    }

    public fun change(transform: (BackupSettings) -> BackupSettings) {
        chosen.update(transform)
        launchCatchUp { record.settings = chosen.value }
    }

    /** To be called whenever the app comes to the screen: takes in what is new and starts on what is left. */
    public fun opened() {
        launchCatchUp()
    }

    /** Uploads what is left without waiting out any rest. Works only while the app is on the screen. */
    public fun tryNow() {
        launchCatchUp(visibly = true)
    }

    /** Sends the item [key] again although the server refused it, or all it refused. */
    public fun retry(key: MediaKey? = null) {
        launchCatchUp { record.retry(key) }
    }

    /**
     * Copies what another app handed over and [open] reads, for that may work only for as long as the app is on the
     * screen. A copy is to be [sent][send] or [dropped][drop].
     */
    public suspend fun take(
        name: String?,
        open: () -> InputStream,
    ): Taken {
        var taken: Taken = Taken.Refused.UNREADABLE
        try {
            withContext(io) {
                swept.join()
                try {
                    taken = open().use { copies.take(name, it) { ensureActive() } }
                } catch (_: IOException) {
                    // Then it stays unreadable.
                }
            }
        } catch (e: CancellationException) {
            // Whoever asked never learns of a copy that was done just then.
            (taken as? Taken.Copied)?.let { drop(listOf(it.file)) }
            throw e
        }
        return taken
    }

    /**
     * Has the copies of shared [files] uploaded to [target] as soon as the user's settings allow, also when the backup
     * is off. Works to the end when whoever asked is gone; says false when nobody is signed in any more or the phone
     * cannot keep it.
     */
    public suspend fun send(
        files: List<SharedFile>,
        target: ShareTarget,
    ): Boolean =
        scope
            .async(io) {
                control.withLock {
                    if (record.user == null || !files.all { copies.has(it.id) }) return@withLock false
                    try {
                        record.share(files, target)
                    } catch (e: SQLException) {
                        Log.w(LOG_TAG, "cannot write the record", e)
                        return@withLock false
                    }
                    catchUp(visibly = true)
                    true
                }
            }.await()

    /** Deletes copies that are not to be sent. */
    public fun drop(files: List<SharedFile>) {
        scope.launch(io) { files.forEach { copies.delete(it.id) } }
    }

    /** Gives up on the shared file [key] that the server refused. */
    public fun discard(key: MediaKey) {
        launchCatchUp {
            record.files(key.volume, key.id).firstOrNull()?.takeIf { key.volume == SHARED_VOLUME }?.let {
                record.forget(it.localId)
                copies.delete(it.localId)
            }
        }
    }

    /** The folders with photos or videos the app may see, the camera's first and then by size. */
    public suspend fun folders(): List<Folder> =
        withContext(io) {
            index
                .folders()
                .sortedWith(compareBy({ it.path != CAMERA_FOLDER }, { -(it.photos + it.videos) }, { it.path }))
        }

    /** What the backup knows about an item of the media store, null when it has not looked at it. */
    public fun file(key: MediaKey): Flow<BackedFile?> =
        record.revision
            .map { record.files(key.volume, key.id).firstOrNull() }
            .conflate()
            .distinctUntilChanged()
            .flowOn(io)

    /** Which of the files with these SHA-256 [hashes] it knows the server to have had. */
    public suspend fun atServer(hashes: List<String>): Set<String> = withContext(io) { record.atServer(hashes) }

    /** What it has read of files at [sinceMillis] or later, which others need not read again. */
    public suspend fun hashes(sinceMillis: Long): List<FileHash> = withContext(io) { record.hashes(sinceMillis) }

    /** Brings the record in line with who is signed in and returns whether anything is to be done anew. */
    private suspend fun handOver(state: SessionState): Boolean {
        when (state) {
            SessionState.Starting -> {
                return false
            }

            // The server signed the device out; the same user may go on where this stopped. Told here because a job
            // that learned of it may be cancelled before it can.
            is SessionState.Expired -> {
                if (chosen.value.on) tell(Waiting.SIGNED_OUT)
            }

            SessionState.SignedOut -> {
                if (record.user == null) return false
                forget()
            }

            is SessionState.SignedIn -> {
                if (record.device == state.device.id) return false
                if (record.user.let { it != null && it != state.me.id }) forget()
                record.belongTo(state.me.id, state.device.id)
            }
        }
        return true
    }

    private suspend fun forget() {
        Occasion.entries.forEach(jobs::cancel)
        jobs.cancelTransfer()
        run.stop()
        record.clear()
        copies.keepOnly(emptySet())
        chosen.value = record.settings
        notice.show(null)
    }

    private fun launchCatchUp(
        visibly: Boolean = false,
        first: () -> Unit = {},
    ) = scope.launch(io) {
        control.withLock {
            first()
            catchUp(visibly)
        }
    }

    private suspend fun catchUp(visibly: Boolean = false) {
        access.value = index.access()
        val settings = chosen.value
        val missing =
            when {
                session.first() !is SessionState.SignedIn -> Waiting.SIGNED_OUT
                settings.on -> settings.missing(access.value)
                else -> null
            }
        // Whether the local network may be reached is for a run to find out.
        if (missing == null && record.toldOf != Waiting.LOCAL_NETWORK) tell(null)
        look(settings)
        if (access.value.locations) record.redoStripped()
        record.wake()
        val lane = settings.lane(missing)
        val left = record.left(lane)
        plan(missing, at = Duration.ZERO)
        if (visibly || left.all > MANY || record.leftBytes(lane) > MUCH) {
            plan(settings, missing, left, Duration.ZERO).find { it.occasion == Occasion.LEFT }?.let {
                jobs.transfer(it.conditions)
            }
        }
    }

    /** Runs for a job Android started for [occasion]; null is the transfer the user sees. */
    internal suspend fun run(occasion: Occasion?): Waiting? {
        synchronized(active) { occasion?.let(active::add) }
        try {
            if (occasion != Occasion.LEFT) withContext(io) { fallBack() }
            return run.join()
        } catch (_: CancellationException) {
            currentCoroutineContext().ensureActive()
            // Not this job was stopped but the run, because the record changes hands.
            return Waiting.TURN
        } finally {
            synchronized(active) { active.remove(occasion) }
        }
    }

    /** Has the rest taken up again should Android kill the app during the run; [finished] replaces it. */
    private suspend fun fallBack() =
        control.withLock {
            val goesOn = chosen.value.on || record.left(Lane.SHARED).all > 0
            if (goesOn && synchronized(active) { Occasion.LEFT !in active }) jobs.schedule(fallback(chosen.value))
        }

    /** Asks for the next turn after a run for [occasion] ended in [waiting]. */
    internal suspend fun finished(
        occasion: Occasion?,
        waiting: Waiting?,
    ) = withContext(io) {
        control.withLock {
            tell(waiting)
            plan(waiting, again = occasion)
        }
    }

    /** Android took the job for [occasion] away before it was done. */
    internal fun interruptedBy(occasion: Occasion) {
        scope.launch(io) { control.withLock { plan(waiting = null, again = occasion) } }
    }

    /** The phone or the app started anew, which loses the job that waits for new media. */
    internal fun restarted(): Job = launchCatchUp()

    /** Files dealt with and left, for the notification of a long transfer. */
    internal val progress: Flow<Progress> =
        combine(record.revision, engine.done) { _, done ->
            Progress(done, record.left(chosen.value.lane(chosen.value.missing(access.value))).all)
        }.conflate()
            .distinctUntilChanged()
            .flowOn(io)

    /**
     * Asks Android for what [waiting] leaves to do. The job for new media is used up by its turn, named in [again];
     * asked for before that, it would forget what it has seen. The routine comes back by itself, and asked for anew it
     * would run at once.
     */
    private fun plan(
        waiting: Waiting?,
        again: Occasion? = null,
        at: Duration? = null,
    ) {
        val settings = chosen.value
        // Asking anew would end a job that runs.
        val running = synchronized(active) { active.toSet() }

        val lane = settings.lane(waiting)

        fun wake(occasion: Occasion) =
            plan(settings, waiting, record.left(lane), record.lastRun.rest(record.nextDueMillis(ALL, lane), now()))
                .find { it.occasion == occasion }

        if (Occasion.ROUTINE !in running) {
            val wake = wake(Occasion.ROUTINE)
            if (wake == null) {
                jobs.cancel(Occasion.ROUTINE)
            } else if (!jobs.knows(wake)) {
                jobs.schedule(wake)
            }
        }
        if (Occasion.MEDIA !in running) {
            val wake = wake(Occasion.MEDIA)
            if (wake == null) {
                jobs.cancel(Occasion.MEDIA)
            } else if (again == Occasion.MEDIA || !listening || !jobs.knows(wake)) {
                jobs.schedule(wake)
                listening = true
                // What came since the last look woke nobody.
                look(settings)
            }
        }
        if (Occasion.LEFT !in running) {
            val wake = wake(Occasion.LEFT)
            if (wake == null) jobs.cancel(Occasion.LEFT) else jobs.schedule(wake.copy(delay = at ?: wake.delay))
        }
    }

    /** Takes in what is new, unless Android hides it: then all would seem to be gone. */
    private fun look(settings: BackupSettings) {
        if (settings.on && settings.missing(index.access()) == null) scanner.scan(settings)
    }

    private suspend fun tell(waiting: Waiting?) {
        // Signing out in the app is no news to the user, only that the server did it.
        val known = waiting == Waiting.SIGNED_OUT && session.first() == SessionState.SignedOut
        val needed = waiting.takeIf { it in NEEDS_USER && !known && chosen.value.on }
        if (needed == record.toldOf) return
        record.toldOf = needed
        notice.show(needed)
    }

    public companion object {
        /** The backup of this phone for whoever [session] says is signed in. Call it once and keep the instance. */
        public fun create(
            context: Context,
            session: Flow<SessionState>,
        ): Backup {
            val app = context.applicationContext
            return Backup(
                Record(BundledSQLiteDriver(), app.getDatabasePath("backup.db").path, System::currentTimeMillis),
                MediaStoreIndex(app),
                Copies(app.noBackupFilesDir.resolve("received")),
                deviceState(app),
                session,
                AndroidJobs(app),
                Notifications(app)::show,
                CoroutineScope(SupervisorJob() + Dispatchers.Default + storageFull),
                mayReach = LocalNetwork(app)::mayReach,
            )
        }

        /** Most likely the phone's storage is full, which must not take the app down; anything else is a bug. */
        private val storageFull =
            CoroutineExceptionHandler { _, e ->
                if (e !is SQLException) throw e
                Log.w(LOG_TAG, "cannot write the record", e)
            }

        /** From here on a transfer may outlast what Android grants a job off the screen. */
        private const val MANY = 20
        private const val MUCH = 200L * 1024 * 1024
        private val ALL = MediaKind.entries.toSet()
    }
}

internal const val LOG_TAG = "Backup"

/** Implemented by the app's `Application`, where the jobs Android starts look for the backup. */
public interface BackupHost {
    public val backup: Backup
}

internal data class Progress(
    val done: Int,
    val left: Int,
)

/** Why files are left although no run is under way and nothing is missing that the user has to give. */
internal fun idle(
    settings: BackupSettings,
    device: DeviceState,
    left: Count,
    resting: Duration,
): Waiting? {
    val holds = MediaKind.entries.filter { left.of(it) > 0 }.map { settings.hold(device, it) }
    return when {
        holds.isEmpty() -> null
        null !in holds -> holds.first()
        resting > Duration.ZERO -> Waiting.SERVER
        else -> Waiting.TURN
    }
}
