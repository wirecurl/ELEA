package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.media.MediaIndex
import elea.media.MediaItem
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.hashed
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.transform
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset
import kotlin.time.Duration.Companion.days
import kotlin.time.Duration.Companion.milliseconds

@Serializable
private class UploadConfirm(
    val sha256: List<String>,
)

@Serializable
private class UploadConfirmed(
    val stored: Set<String>,
)

/** Asks which files the server keeps, by their SHA-256, as safely as whoever removes another copy needs it. */
internal suspend fun ApiClient.kept(sha256: List<String>): Set<String> =
    send<UploadConfirm, UploadConfirmed>("POST", "api/uploads/confirm", UploadConfirm(sha256)).stored

/** Why nothing can be removed now. */
public enum class SpaceProblem {
    /** The server cannot be reached, and only it can say what is safe there. */
    OFFLINE,

    /** The server, or something in its place, answers but not as it should. */
    SERVER,

    /** The server is too old to say what is safe there. */
    OLD_SERVER,

    /** The app may not see every photo and video, or not as they are. */
    ACCESS,
}

/** Why something stays after all. */
public enum class Stays {
    /** It changed since it was shown, or something came that belongs to it. */
    CHANGED,
    UNREADABLE,

    /** The server does not confirm that it has it. */
    NOT_SAFE,
}

/** A file to ask Android about. */
public data class PhoneMedia(
    val key: MediaKey,
    val kind: MediaKind,
)

public sealed interface SpaceState {
    public data object Idle : SpaceState

    /** The files are read again, of which [done] bytes of [all] are. */
    public data class Checking(
        val done: Long,
        val all: Long,
    ) : SpaceState

    /** Not all may go, which the user hears before anything does. */
    public data class Checked(
        val ready: Amount,
        /** How many photos and videos stay, and why. */
        val staying: Map<Stays, Int>,
    ) : SpaceState

    /** Android's own question about [files] is due, or open once it [is shown][isShown]. */
    public class Asking internal constructor(
        public val files: List<PhoneMedia>,
        public val isShown: Boolean = false,
    ) : SpaceState

    /** It is over: [removed] is really gone from the phone, of what was [planned]. */
    public data class Done(
        val removed: Amount,
        val planned: Amount,
        val problem: SpaceProblem? = null,
    ) : SpaceState
}

/**
 * Removes from the phone what is safe on the server. Nothing but Android's own question to the user removes anything;
 * this decides what that question is about. A file may go when it was just read, its content is what the server has as
 * the file of a photo outside the trash, which the server says right before the question, and the same holds for
 * everything that belongs to it. One thing is done at a time, for as long as the library is open; what was asked is
 * kept in [file], so that what became of it can be told after the app died.
 */
public class Space internal constructor(
    private val database: Database,
    private val revision: Flow<Long>,
    private val scope: CoroutineScope,
    private val file: File,
    private val now: () -> Long = System::currentTimeMillis,
    private val zone: () -> ZoneId = ZoneId::systemDefault,
    /** Asks the server which of these files it keeps, by their SHA-256. */
    private val confirm: suspend (List<String>) -> Set<String>,
) {
    private val turn = Mutex()
    private var checking: Job? = null
    private var kept = load()

    /** What is left to ask about; null after the app died. */
    private var run: Run? = null

    private val mutableRules = MutableStateFlow(kept.rules)
    private val mutableState = MutableStateFlow(kept.account?.takeIf { it.asked.isEmpty() }.told())

    public val rules: StateFlow<SpaceRules> = mutableRules.asStateFlow()
    public val state: StateFlow<SpaceState> = mutableState.asStateFlow()

    /** Whether it is still to be told what became of a question. */
    private val hasAsked: Boolean get() =
        kept.account
            ?.asked
            .orEmpty()
            .isNotEmpty()

    private class Run(
        val index: MediaIndex,
        val rules: SpaceRules,
        var left: List<Spare>,
    )

    public fun setRules(rules: SpaceRules) {
        mutableRules.value = rules
        scope.launch { turn.withLock { keep(kept.copy(rules = rules)) } }
    }

    /** What the phone can spare by the [rules] as far as the store knows, and again whenever that may have changed. */
    public fun spares(index: MediaIndex): Flow<Spares> =
        combine(revision, rules) { _, rules -> rules }
            .conflate()
            .transform { rules ->
                emit(read(index, rules))
                delay(PAUSE)
            }.flowOn(Dispatchers.IO)

    private fun read(
        index: MediaIndex,
        rules: SpaceRules,
    ): Spares {
        // What it may not see may belong to what it sees.
        val sees = index.access().let { it.all && it.locations }
        val favourites = if (sees && rules.keepFavourites) favourites(index) else emptySet()
        val today = Instant.ofEpochMilli(now()).atZone(zone()).toLocalDateTime()
        val until = rules.keepDays?.let { today.minusDays(it.toLong()).toInstant(ZoneOffset.UTC).toEpochMilli() }
        return database.scan { connection ->
            readSpares(connection) { item, takenAt ->
                sees && (until == null || takenAt < until) && item.key !in favourites
            }
        }
    }

    private fun favourites(index: MediaIndex) = index.volumes().flatMapTo(HashSet(), index::favourites)

    /** Reads [spares] again and asks the server about them. */
    public fun check(
        index: MediaIndex,
        spares: List<Spare>,
    ) {
        checking?.cancel()
        checking =
            scope.launch {
                turn.withLock {
                    settle(index)
                    if (hasAsked) return@withLock
                    keep(kept.copy(account = null))
                    try {
                        val checked = Run(index, rules.value, spares)
                        val staying = checked.examine()
                        run = checked
                        mutableState.value = SpaceState.Checked(total(checked.left), staying)
                        if (staying.isEmpty() && checked.left.isNotEmpty()) begin(checked)
                    } catch (e: CancellationException) {
                        keep(kept.copy(account = null))
                        mutableState.value = SpaceState.Idle
                        throw e
                    } catch (e: Stopped) {
                        end(e.problem)
                    }
                }
            }
    }

    /** Stops what [check] began, before anything was asked. */
    public fun cancel() {
        checking?.cancel()
    }

    /** Goes on with what is [ready][SpaceState.Checked.ready]. */
    public fun proceed() {
        scope.launch {
            turn.withLock {
                val run = run
                if (mutableState.value is SpaceState.Checked && run != null) begin(run)
            }
        }
    }

    /** To be called when Android's question is on its way to the user. */
    public fun shown() {
        val asking = mutableState.value as? SpaceState.Asking ?: return
        mutableState.value = SpaceState.Asking(asking.files, isShown = true)
    }

    /**
     * To be called whenever the app is in front again, so that no question of Android's can be open: looks what became
     * of the last one, be it from before the app died, and goes on.
     */
    public fun returned(index: MediaIndex) {
        scope.launch {
            turn.withLock {
                val state = mutableState.value
                if (state !is SpaceState.Asking || state.isShown) settle(index)
            }
        }
    }

    /** Forgets what is over, or was checked and not wanted. */
    public fun dismiss() {
        scope.launch {
            turn.withLock {
                if (hasAsked) return@withLock
                run = null
                keep(kept.copy(account = null))
                mutableState.value = SpaceState.Idle
            }
        }
    }

    /** Leaves what may go and says how many stay. */
    private suspend fun Run.examine(): Map<Stays, Int> {
        val staying = HashMap<Stays, Int>()

        fun keepOnly(
            still: List<Spare>,
            why: Stays,
        ) {
            if (still.size < left.size) staying[why] = left.size - still.size
            left = still
        }
        val all = left.sumOf { it.amount.bytes }
        var done = 0L
        mutableState.value = SpaceState.Checking(done, all)
        keepOnly(unchanged(left), Stays.CHANGED)
        // Before minutes of reading, and once more after them.
        keepOnly(confirmed(left), Stays.NOT_SAFE)
        val same = ArrayList<Spare>()
        var unreadable = 0
        for (spare in left) {
            val contents = spare.files.map { contentOf(index, it.item) }
            when {
                contents.any { it == null } -> unreadable += 1
                contents == spare.files.map { it.sha256 } -> same += spare
                else -> staying.merge(Stays.CHANGED, 1, Int::plus)
            }
            done += spare.amount.bytes
            mutableState.value = SpaceState.Checking(done, all)
        }
        if (unreadable > 0) staying[Stays.UNREADABLE] = unreadable
        left = same
        return staying
    }

    /** The SHA-256 of what [item] is made of now, with the position in it; null when it cannot be read. */
    private suspend fun contentOf(
        index: MediaIndex,
        item: MediaItem,
    ): String? {
        val context = currentCoroutineContext()
        return try {
            index.open(item.key, item.kind, locations = true).use { it.hashed { context.ensureActive() } }.sha256
        } catch (_: IOException) {
            null
        }
    }

    /** Those of [spares] the media store lists as they were, with nothing new that belongs to them. */
    private fun Run.unchanged(spares: List<Spare>): List<Spare> {
        if (!index.access().let { it.all && it.locations }) throw Stopped(SpaceProblem.ACCESS)
        val here = HashMap<MediaKey, MediaItem>()
        val shots = HashMap<Shot, MutableSet<MediaKey>>()
        val folders = spares.flatMap { it.files }.groupBy({ it.item.key.volume }, { it.item.folder })
        for (volume in index.volumes()) {
            index.items(volume, folders[volume.name]?.toSet() ?: continue).forEach {
                here[it.key] = it
                shots.getOrPut(it.shot, ::HashSet) += it.key
            }
        }
        val favourites = if (rules.keepFavourites) favourites(index) else emptySet()
        return spares.filter { spare ->
            val own = spare.files.mapTo(HashSet()) { it.item.key }
            spare.files.all { (item) ->
                here[item.key]?.isStill(item) == true && item.key !in favourites &&
                    own.containsAll(shots[item.shot].orEmpty())
            }
        }
    }

    private fun MediaItem.isStill(before: MediaItem) =
        size == before.size && modifiedSeconds == before.modifiedSeconds && generation == before.generation &&
            folder == before.folder && name == before.name

    /** Those of [spares] of which the server says now that it keeps every file. */
    private suspend fun confirmed(spares: List<Spare>): List<Spare> {
        val hashes = spares.flatMap { spare -> spare.files.map { it.sha256 } }.distinct()
        val safe = HashSet<String>()
        try {
            hashes.chunked(CONFIRMED_AT_ONCE).forEach { safe += confirm(it) }
        } catch (e: ApiException) {
            throw Stopped(
                when (e) {
                    is ApiException.Unreachable -> SpaceProblem.OFFLINE
                    is ApiException.Refused -> problem(e.status)
                    is ApiException.Unexpected -> problem(e.status)
                },
            )
        }
        return spares.filter { spare -> spare.files.all { it.sha256 in safe } }
    }

    private fun problem(status: Int) =
        if (status == NOT_FOUND || status == METHOD_NOT_ALLOWED) SpaceProblem.OLD_SERVER else SpaceProblem.SERVER

    private suspend fun begin(run: Run) {
        keep(kept.copy(account = Account(planned = total(run.left))))
        ask(run)
    }

    /** Has the next files asked about that still may go, or ends. */
    private suspend fun ask(run: Run) {
        try {
            while (run.left.isNotEmpty()) {
                val part = run.left.takeFiles(ASKED_AT_ONCE)
                run.left = run.left.drop(part.size)
                val still = confirmed(run.unchanged(part))
                if (still.isEmpty()) continue
                val versions = run.index.volumes().associate { it.name to it.version }
                val account = kept.account ?: return
                keep(kept.copy(account = account.copy(asked = still.map { Asked(it, versions) })))
                mutableState.value =
                    SpaceState.Asking(still.flatMap { it.files }.map { PhoneMedia(it.item.key, it.item.kind) })
                return
            }
            end()
        } catch (e: Stopped) {
            end(e.problem)
        }
    }

    private fun List<Spare>.takeFiles(most: Int): List<Spare> {
        var files = 0
        return takeWhile { spare ->
            files += spare.files.size
            files <= most || files == spare.files.size
        }
    }

    /** Counts what the last question removed and goes on unless that was nothing. */
    private suspend fun settle(index: MediaIndex) {
        val account = kept.account?.takeIf { hasAsked } ?: return
        // Without it everything would look gone.
        if (!index.access().all) return
        val gone = Gone(index, account.asked)
        val removed = account.asked.fold(Amount()) { sum, asked -> sum + gone.amount(asked) }
        keep(kept.copy(account = account.copy(removed = account.removed + removed, asked = emptyList())))
        val run = run
        if (run != null && removed.files > 0) ask(run) else end()
    }

    private fun end(problem: SpaceProblem? = null) {
        run = null
        mutableState.value = kept.account.told(problem)
    }

    /** What the media store has no longer. */
    private class Gone(
        index: MediaIndex,
        asked: List<Asked>,
    ) {
        private val volumes = index.volumes().associateBy { it.name }
        private val here =
            asked.flatMap { it.files }.groupBy({ it.volume }, { it.folder }).flatMap { (name, folders) ->
                volumes[name]?.let { index.items(it, folders.toSet()) }.orEmpty()
            }
        private val keys = here.mapTo(HashSet()) { it.key }
        private val names = here.mapTo(HashSet()) { Triple(it.key.volume, it.folder, it.name) }

        fun amount(asked: Asked): Amount {
            val gone = asked.files.filter(::isGone)
            val all = gone.size == asked.files.size
            return Amount(
                photos = if (all && !asked.isVideo) 1 else 0,
                videos = if (all && asked.isVideo) 1 else 0,
                files = gone.size,
                bytes = gone.sumOf { it.size },
            )
        }

        private fun isGone(file: AskedFile): Boolean {
            val volume = volumes[file.volume] ?: return false
            // The media store may have given its ids anew.
            if (volume.version != file.version) return Triple(file.volume, file.folder, file.name) !in names
            return MediaKey(file.volume, file.id) !in keys
        }
    }

    private class Stopped(
        val problem: SpaceProblem,
    ) : Exception()

    @Serializable
    private data class Kept(
        val rules: SpaceRules = SpaceRules(),
        val account: Account? = null,
    )

    /** What came of it so far. */
    @Serializable
    private data class Account(
        val planned: Amount,
        val removed: Amount = Amount(),
        /** What the user is being asked about. */
        val asked: List<Asked> = emptyList(),
    )

    @Serializable
    private class Asked(
        val isVideo: Boolean,
        val files: List<AskedFile>,
    ) {
        constructor(spare: Spare, versions: Map<String, String>) : this(
            spare.amount.videos > 0,
            spare.files.map { (item) ->
                AskedFile(
                    item.key.volume,
                    versions[item.key.volume].orEmpty(),
                    item.key.id,
                    item.folder,
                    item.name,
                    item.size,
                )
            },
        )
    }

    @Serializable
    private class AskedFile(
        val volume: String,
        val version: String,
        val id: Long,
        val folder: String,
        val name: String,
        val size: Long,
    )

    private fun Account?.told(problem: SpaceProblem? = null): SpaceState =
        when {
            this != null -> SpaceState.Done(removed, planned, problem)
            problem != null -> SpaceState.Done(Amount(), Amount(), problem)
            else -> SpaceState.Idle
        }

    private fun load(): Kept =
        try {
            if (file.exists()) JSON.decodeFromString<Kept>(file.readText()) else Kept()
        } catch (_: IOException) {
            Kept()
        } catch (_: SerializationException) {
            Kept()
        }

    private fun keep(now: Kept) {
        kept = now
        try {
            val written = file.resolveSibling("${file.name}.new")
            FileOutputStream(written).use {
                it.write(JSON.encodeToString(now).encodeToByteArray())
                it.fd.sync()
            }
            Files.move(written.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE)
        } catch (_: IOException) {
            // A phone so full needs this most; only after the app died there is nothing to tell then.
        }
    }

    private companion object {
        val JSON = Json { ignoreUnknownKeys = true }
        val PAUSE = 300.milliseconds
        const val NOT_FOUND = 404
        const val METHOD_NOT_ALLOWED = 405

        /** The server takes no more at a time. */
        const val CONFIRMED_AT_ONCE = 200

        /** Android refuses more in one question. */
        const val ASKED_AT_ONCE = 2000
    }
}
