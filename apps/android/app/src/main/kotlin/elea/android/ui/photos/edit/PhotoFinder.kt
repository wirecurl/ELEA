package elea.android.ui.photos.edit

import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.snapshotFlow
import elea.core.Mask
import elea.core.PhotoPerson
import elea.core.PhotoPersons
import elea.core.Subject
import elea.core.SubjectKind
import elea.core.subjectOf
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
    findPersons: suspend () -> PhotoPersons,
    /** Says where each of these is. */
    place: suspend (List<PhotoPerson>) -> List<FoundPerson>,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    private val maps = mutableMapOf<SubjectKind, Shared<String?>>()
    private val known = mutableStateMapOf<SubjectKind, String>()
    private val persons = Shared(findPersons)
    private val places = Shared { place(persons.get().persons) }

    /** Names the map of what is of this [kind], which is none of persons; null when the photo has no clear one. */
    suspend fun find(kind: SubjectKind): String? =
        known[kind] ?: maps.getOrPut(kind) { Shared { find.invoke(kind) } }.get()?.also { known.putIfAbsent(kind, it) }

    suspend fun findPersons(): PhotoPersons = persons.get()

    /** The same with where each of them is, which is much more to keep. */
    suspend fun placePersons(): List<FoundPerson> = places.get()

    /**
     * Learns from [masks] where what is of this [kind] is, which nobody has to look for again once they are gone, until it
     * is cancelled.
     */
    suspend fun learnFrom(
        kind: SubjectKind,
        masks: () -> List<Mask>,
    ) = snapshotFlow { masks().subjectOf(kind)?.map }.collect { if (it != null) known[kind] = it }

    /** What is known of this [kind] without asking. */
    fun knownOf(kind: SubjectKind): Subject? = known[kind]?.let { Subject(it, kind) }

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
            findPersons = { library.subjectMaps.findPersons(key) },
            place = { foundOf(library, key, it) },
        )
    }
