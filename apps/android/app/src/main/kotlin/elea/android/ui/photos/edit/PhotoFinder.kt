package elea.android.ui.photos.edit

import androidx.compose.runtime.Composable
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import elea.core.SubjectKind
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel

/**
 * Has the server find what is in one photo, each thing once for all who ask, and knows it as long as the editor is
 * open, over a rotation too. Giving up ends a request only when nobody else waits for it. To be used on the main thread.
 */
internal class PhotoFinder(
    /** Names the map of what is of this kind; null when the photo has no clear one. */
    private val find: suspend (SubjectKind) -> String?,
    findPersons: suspend () -> List<FoundPerson>,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    private val maps = mutableMapOf<SubjectKind, Shared<String?>>()
    private val persons = Shared(findPersons)

    /** Names the map of what is of this [kind], which is none of persons; null when the photo has no clear one. */
    suspend fun find(kind: SubjectKind): String? = maps.getOrPut(kind) { Shared { find.invoke(kind) } }.get()

    suspend fun findPersons(): List<FoundPerson> = persons.get()

    /** What [ask] answers, which is asked again only after it failed or all gave up. */
    private inner class Shared<T>(
        private val ask: suspend () -> T,
    ) {
        private var request: Request<T>? = null

        suspend fun get(): T {
            val request = request ?: Request(work.async { ask() }).also { request = it }
            request.waiting += 1
            try {
                return request.answer.await()
            } finally {
                request.waiting -= 1
                if (request.waiting == 0) request.answer.cancel()
                if (request.answer.isCancelled && this.request === request) this.request = null
            }
        }
    }

    private class Request<T>(
        val answer: Deferred<T>,
    ) {
        var waiting = 0
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

/** For the photo with this [key]. */
@Composable
internal fun rememberPhotoFinder(
    library: Library,
    key: Long,
): PhotoFinder =
    retain(library, key) {
        PhotoFinder(
            // The map comes first: a mask without it could not be drawn.
            find = { kind -> library.subjectMaps.find(key, kind)?.also { library.subjectMaps.map(key, it) } },
            findPersons = { personsOf(library, key) },
        )
    }
