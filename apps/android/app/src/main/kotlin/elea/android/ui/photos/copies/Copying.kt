package elea.android.ui.photos.copies

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import elea.android.ui.photos.Handed
import elea.core.ApiException
import elea.core.problem
import elea.store.CopyItem
import elea.store.CopyOrder
import elea.store.CopyProgress
import elea.store.CopyWish
import elea.store.LastCopies
import elea.store.Library
import elea.store.NoRoom
import elea.store.SavedFile
import elea.store.Timeline
import elea.store.itemsOf
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.UUID
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeMark
import kotlin.time.TimeSource
import elea.core.Problem as Unreached

/** The photos and videos to copy, and what of them the choices depend on. */
internal data class CopySubject(
    val keys: List<Long>,
    val videos: Int,
    val livePhotos: Int,
) {
    val count: Int get() = keys.size
    val isOnlyVideos: Boolean get() = videos == count
}

/** Those of the [timeline] with these [keys], in its order. */
internal fun copySubject(
    timeline: Timeline,
    keys: LongArray,
): CopySubject {
    val wanted = keys.toHashSet()
    val indices = (0 until timeline.size).filter { timeline.key(it) in wanted }
    return CopySubject(indices.map(timeline::key), indices.count(timeline::isVideo), indices.count(timeline::isLive))
}

/** Who makes the copies. */
internal interface CopySource {
    /** Null when one of the assets is gone. */
    suspend fun order(
        keys: List<Long>,
        wish: CopyWish,
    ): CopyOrder?

    suspend fun progress(order: CopyOrder): CopyProgress

    /** Null when the asset is gone. */
    suspend fun save(
        order: CopyOrder,
        item: CopyItem,
        directory: File,
        onBytes: (Long) -> Unit,
    ): SavedFile?

    fun forget(order: CopyOrder)

    suspend fun last(): LastCopies

    suspend fun remember(last: LastCopies)
}

internal fun copiesOf(library: Library) =
    object : CopySource {
        override suspend fun order(
            keys: List<Long>,
            wish: CopyWish,
        ) = library.copies.order(keys, wish)

        override suspend fun progress(order: CopyOrder) = library.copies.progress(order)

        override suspend fun save(
            order: CopyOrder,
            item: CopyItem,
            directory: File,
            onBytes: (Long) -> Unit,
        ) = library.copies.save(order, item, directory, onBytes)

        override fun forget(order: CopyOrder) = library.copies.forget(order)

        override suspend fun last() = library.copies.last()

        override suspend fun remember(last: LastCopies) = library.copies.remember(last)
    }

/** Asks how copies are to be, has the server make them, and gets them ready for another app. */
@Stable
internal class Copying(
    private val scope: CoroutineScope,
    private val source: CopySource,
    /** Where the copies lie for the other app, which [elea.android.ui.photos.Sharing] clears out. */
    private val directory: File,
    private val clock: TimeSource = TimeSource.Monotonic,
) {
    enum class Problem {
        OFFLINE,
        SERVER,
        SERVER_FULL,
        ORIGINALS_AWAY,
        TOO_LARGE,
        TOO_MANY_ORDERS,
        TEXT_NOT_DRAWN,
        PHONE_FULL,
        GONE,
        VERSION_GONE,
        LOST,
        NONE_MADE,
        ;

        /** Whether less of everything would do. */
        val isOfSize: Boolean get() = this == SERVER_FULL || this == TOO_LARGE || this == PHONE_FULL
    }

    sealed interface State {
        /** Asks how the copies are to be, at first as in [wish] if there was one before. */
        @Stable
        class Asking(
            val subject: CopySubject,
            val last: LastCopies,
            val wish: CopyWish? = null,
        ) : State {
            /** Whether the server is being asked for them. */
            var isOrdering by mutableStateOf(false)
                internal set

            var problem: Problem? by mutableStateOf(null)
                internal set
        }

        /** The server makes them. */
        @Stable
        class Making(
            val total: Int,
        ) : State {
            /** How many it is done with. */
            var done by mutableIntStateOf(0)
                internal set
        }

        /** They come to the phone, now the one numbered [item] of [items]. */
        @Stable
        class Fetching(
            val items: Int,
        ) : State {
            var item by mutableIntStateOf(1)
                internal set

            /** How much of all is there, told by the thread that writes. */
            var bytes by mutableLongStateOf(0)
                internal set
        }

        /** All are there but those that [failed]. */
        data class Ready(
            val files: List<Handed>,
            val failed: Int,
        ) : State

        data class Failed(
            val problem: Problem,
            val subject: CopySubject,
            val isFullSize: Boolean,
            /** How many copies there were to be. */
            val count: Int = subject.count,
        ) : State
    }

    /** What was ordered and what of it is here, for as long as it is not handed over. */
    private class Run(
        val subject: CopySubject,
        val wish: CopyWish,
        val directory: File,
    ) {
        val items = wish.itemsOf(subject.keys)
        var order: CopyOrder? = null
        val saved = HashMap<CopyItem, Handed.Saved>()
    }

    /** Null while there is nothing to tell. */
    var state: State? by mutableStateOf(null)
        private set

    private var job: Job? = null
    private var run: Run? = null

    fun ask(subject: CopySubject) = askAgain(subject, wish = null)

    private fun askAgain(
        subject: CopySubject,
        wish: CopyWish?,
    ) {
        dismiss()
        job = scope.launch { state = State.Asking(subject, source.last(), wish) }
    }

    /** Orders the copies the question is about. */
    fun order(wish: CopyWish) {
        val asking = state as? State.Asking ?: return
        if (asking.isOrdering) return
        asking.isOrdering = true
        asking.problem = null
        job =
            scope.launch {
                source.remember(LastCopies(wish.longestSide, wish.text ?: asking.last.text))
                val run = Run(asking.subject, wish, directory.resolve(UUID.randomUUID().toString()))
                asking.problem =
                    problemOf {
                        val order = source.order(run.subject.keys, wish)
                        if (order == null) {
                            Problem.GONE
                        } else {
                            run.order = order
                            this@Copying.run = run
                            null
                        }
                    }
                asking.isOrdering = false
                if (run.order != null) follow(run)
            }
    }

    /** Goes on where it could not without a connection, and asks once more after anything else. */
    fun retry() {
        val failed = state as? State.Failed ?: return
        val run = run
        if (run == null || failed.problem != Problem.OFFLINE) return askAgain(failed.subject, run?.wish)
        state = State.Making(run.items.size)
        job = scope.launch { follow(run) }
    }

    /** Ends it, or takes back what it told. Nothing stays, here or on the server. */
    fun dismiss() {
        job?.cancel()
        run?.let {
            it.order?.let(source::forget)
            it.directory.deleteRecursively()
        }
        handedOver()
    }

    /** The files are another app's now, which nobody hears of when it is done. */
    fun handedOver() {
        job = null
        run = null
        state = null
    }

    private suspend fun follow(run: Run) {
        var ready: State.Ready? = null
        val problem =
            problemOf {
                ready = finish(run)
                if (ready == null) Problem.GONE else Problem.NONE_MADE.takeIf { run.saved.isEmpty() }
            }
        if (problem != Problem.OFFLINE) {
            // What is here is all there is to come, and the server's disk is not for keeping it.
            run.order?.let(source::forget)
            run.order = null
        }
        state =
            if (problem ==
                null
            ) {
                ready
            } else {
                State.Failed(problem, run.subject, run.wish.longestSide == null, run.items.size)
            }
    }

    /** Null when one of the assets is gone. */
    private suspend fun finish(run: Run): State.Ready? {
        var lost = 0
        while (true) {
            val order =
                run.order ?: bridged { source.order(run.subject.keys, run.wish) }?.also { run.order = it }
                    ?: return null
            try {
                val failed = made(order, run.items.size)
                val missing = fetched(run, order, failed)
                return State.Ready(run.items.mapNotNull(run.saved::get), failed.size + missing)
            } catch (e: ApiException.Refused) {
                // Android stops an app nobody looks at, and the server gives up on who is silent. Nor do copies outlast
                // a server that starts anew.
                if (e.code != LOST || ++lost > MOST_LOST) throw e
                run.order = null
            }
        }
    }

    /** Waits until the server is done, and says which it could not make. */
    private suspend fun made(
        order: CopyOrder,
        count: Int,
    ): Set<CopyItem> {
        val making = State.Making(count)
        state = making
        var pause = FIRST_PAUSE
        while (true) {
            val progress = bridged { source.progress(order) }
            making.done = progress.made + progress.failed.size
            if (progress.isDone) return progress.failed
            delay(pause)
            pause = minOf(pause * 1.5, LONGEST_PAUSE)
        }
    }

    /** Gets all that did not fail and is not here yet, and says how many of them are gone meanwhile. */
    private suspend fun fetched(
        run: Run,
        order: CopyOrder,
        failed: Set<CopyItem>,
    ): Int {
        val items = run.items.filter { it !in failed }
        val fetching = State.Fetching(items.size)
        state = fetching
        var before = 0L
        var missing = 0
        items.forEachIndexed { index, item ->
            fetching.item = index + 1
            if (item in run.saved) return@forEachIndexed
            // Two assets may have the same name once it is one for a file.
            val directory = run.directory.resolve("$index")
            withContext(Dispatchers.IO) { directory.mkdirs() }
            val saved = bridged { source.save(order, item, directory) { fetching.bytes = before + it } }
            if (saved == null) missing += 1 else run.saved[item] = Handed.Saved(saved.file, saved.mimeType ?: "*/*")
            before = fetching.bytes
        }
        return missing
    }

    /** What [ask] gets, also when the connection is gone for a moment, as between two networks. */
    private suspend fun <T> bridged(ask: suspend () -> T): T {
        var since: TimeMark? = null
        var pause = FIRST_PAUSE
        while (true) {
            try {
                return ask()
            } catch (e: ApiException) {
                val broken = since ?: clock.markNow().also { since = it }
                if (e.problem() != Unreached.Unreachable || broken.elapsedNow() > LONGEST_BRIDGE) throw e
            }
            delay(pause)
            pause = minOf(pause * 1.5, LONGEST_PAUSE)
        }
    }

    private inline fun problemOf(work: () -> Problem?): Problem? =
        try {
            work()
        } catch (_: NoRoom) {
            Problem.PHONE_FULL
        } catch (e: ApiException) {
            when {
                e.problem() == Unreached.Unreachable -> Problem.OFFLINE
                e.isOriginalsAway -> Problem.ORIGINALS_AWAY
                e !is ApiException.Refused -> Problem.SERVER
                else -> PROBLEMS[e.code] ?: Problem.SERVER
            }
        }

    private companion object {
        const val LOST = "copy_not_found"

        /** How often copies that got lost are ordered anew before somebody is asked. */
        const val MOST_LOST = 3
        val FIRST_PAUSE = 500.milliseconds
        val LONGEST_PAUSE = 5.seconds

        /** As long as the server waits for a sign of life. */
        val LONGEST_BRIDGE = 2.minutes

        val PROBLEMS =
            mapOf(
                "insufficient_storage" to Problem.SERVER_FULL,
                "copy_too_large" to Problem.TOO_LARGE,
                "too_many_copies" to Problem.TOO_MANY_ORDERS,
                "text_not_drawable" to Problem.TEXT_NOT_DRAWN,
                "version_not_found" to Problem.VERSION_GONE,
                LOST to Problem.LOST,
            )
    }
}
