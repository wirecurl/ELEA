package elea.backup

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin

/**
 * One piece of [work] that several callers wait for together, so that jobs that overlap never do it twice. It goes on
 * while anyone waits: a job that Android stops leaves the rest to the others, and the last to leave cancels it.
 */
internal class SharedRun<T>(
    private val scope: CoroutineScope,
    private val work: suspend () -> T,
) {
    private class Run<T>(
        val result: Deferred<T>,
        var waiting: Int = 0,
    )

    private val lock = Any()
    private var current: Run<T>? = null

    suspend fun join(): T {
        val run =
            synchronized(lock) {
                val run = current?.takeIf { it.result.isActive } ?: start(current).also { current = it }
                run.waiting++
                run
            }
        try {
            return run.result.await()
        } finally {
            synchronized(lock) { if (--run.waiting == 0) run.result.cancel() }
        }
    }

    /** Ends the work for everyone who waits for it and returns once it has. */
    suspend fun stop() {
        synchronized(lock) { current }?.result?.cancelAndJoin()
    }

    private fun start(previous: Run<T>?) =
        Run(
            scope.async {
                // A cancelled run may still be reading a file.
                previous?.result?.join()
                work()
            },
        )
}
