package elea.android.hidden

import kotlinx.coroutines.delay
import kotlin.time.Duration
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds

/** As long as the server keeps the area open without being asked for anything. */
internal val IDLE_LOCK = 5.minutes

/** How often at most the server hears that somebody is there. */
private val KEEP_OPEN = 30.seconds

/**
 * Tells when nobody has touched the page for so long that it is to close, and the server, by [keepOpen], that somebody
 * has. [clock] has to go on while the phone sleeps.
 */
internal class IdleWatch(
    private val clock: () -> Duration,
    private val keepOpen: () -> Unit,
    private val onIdle: () -> Unit,
) {
    private var last = clock()
    private var told = last
    private val isOver get() = clock() - last >= IDLE_LOCK

    fun touched() {
        // The first touch after the phone has slept comes before what [run] waits for.
        if (isOver) return onIdle()
        last = clock()
        if (last - told < KEEP_OPEN) return
        told = last
        keepOpen()
    }

    /** Watches for as long as it runs, or until nobody was there for too long. */
    suspend fun run() {
        while (!isOver) delay(CHECK)
        onIdle()
    }

    private companion object {
        val CHECK = 5.seconds
    }
}
