package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteException
import elea.core.ApiClient
import elea.core.ApiException
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.ServerInfo
import elea.core.VideoTrim
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.transform
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import okhttp3.Call
import okhttp3.Request
import okhttp3.Response
import okio.Buffer
import okio.BufferedSource
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.time.LocalDate
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource

/** Why the library is not up to date. */
public enum class Problem {
    /** The server cannot be reached. */
    OFFLINE,

    /** The server, or something in its place, answers but not as it should. */
    SERVER,

    /** The phone cannot keep what arrived, most likely because it is full. */
    STORAGE,
}

/** An edit that was possible, and what takes it back; null when everything was like that before. */
public class EditDone<out U : Any> internal constructor(
    public val undo: U?,
)

/** Where the library stands with the server. */
public data class SyncStatus(
    val syncing: Boolean = false,
    /** Whether everything the server has arrived at least once; until then the timeline is still filling. */
    val complete: Boolean = false,
    /** What went wrong last, until something works again. */
    val problem: Problem? = null,
    /** The server signed this device out. Nothing is synced or sent any more; what the store holds stays. */
    val signedOut: Boolean = false,
    /** Changes that have not reached the server yet. */
    val waiting: Int = 0,
)

/**
 * What a signed-in user sees of the server, kept on the phone. The interface reads only from here; [follow] keeps it
 * up to date.
 */
public class Library private constructor(
    public val userId: String,
    private val database: Database,
    private val media: MediaCache,
    private val api: ApiClient,
    private val painter: EditPainter,
    /** Where files of the library itself lie. */
    directory: File,
    /** Where files lie that are handed to other apps. They are gone when the user is. */
    public val shared: File,
) : AutoCloseable {
    private val mirror = Mirror(database)
    private val changes = Changes(database, painter)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** Counts what changed in the store, for those who read from it. */
    private val revision = MutableStateFlow(0L)

    /**
     * Counts what changed only of people and faces. While the server looks for faces, that changes all the time, and
     * whoever shows no people need not read a large timeline again for it.
     */
    private val peopleRevision = MutableStateFlow(0L)
    private val mutableStatus =
        MutableStateFlow(SyncStatus(complete = mirror.isComplete(), waiting = changes.waiting()))

    public val status: StateFlow<SyncStatus> = mutableStatus.asStateFlow()

    private val pictures = KeptPictures(database, media)

    private val outbox = Channel<Unit>(Channel.CONFLATED)

    /** Asks for albums that were read before to be read again if they are outdated. */
    private val outdated = Channel<Unit>(Channel.CONFLATED)

    /** One for each album, so that what is in it is read once at a time. */
    private val readings = ConcurrentHashMap<String, Mutex>()

    /** By album, the number of the last reading that brought all of what is in it. */
    private val readAs = ConcurrentHashMap<String, Long>()

    /** The albums that are open, which [reading] keeps up to date. */
    private val openAlbums = ConcurrentHashMap.newKeySet<String>()

    private val refusals = Refusals(directory.resolve("refusals.json"), scope)

    /** Changes that were undone, each told once, to whoever listens then, also when that was before the app was closed. */
    public val refused: Flow<RefusedChange> = refusals.told

    private val mutableCopied = MutableStateFlow<String?>(null)

    /**
     * Light and colour copied from a photo, as [AssetEdit.colour]. They are gone with this library when the user signs
     * out, as somebody else may sign in next.
     */
    public val copiedColour: StateFlow<String?> = mutableCopied.asStateFlow()

    /** What is on this phone, whether the server has it or not. */
    public val phone: Phone = Phone(database, revision, { revision.update { it + 1 } })

    /** Counts how often the store was brought up to date. */
    private val refreshed = MutableStateFlow(0L)
    private val filesAtServer = PhoneFilesAtServer(database, ::held, ::refresh, { revision.update { it + 1 } })

    /**
     * Finds out after each sync which files of the phone the user hides on the server, for as long as it runs.
     * [backedUp] says which files with these hashes the backup has brought there.
     */
    public suspend fun settleFiles(backedUp: suspend (List<String>) -> Set<String>): Nothing =
        withContext(Dispatchers.IO) {
            refreshed.collect {
                try {
                    if (status.value.complete) filesAtServer.settle(backedUp)
                } catch (_: SQLiteException) {
                    // The phone is full, which the sync tells; the next one tries again.
                }
            }
        }

    private suspend fun held(hashes: List<String>): Set<String> {
        val items =
            buildJsonObject {
                putJsonArray("items") {
                    hashes.forEach { hash ->
                        // No file of the backup has such an id, so only the bytes count.
                        addJsonObject {
                            put("localId", "sha256:$hash")
                            put("role", "photo")
                            put("sha256", hash)
                        }
                    }
                }
            }
        val answer = answered { api.send<JsonObject, Checked>("POST", "api/uploads/check", items) }
        return hashes.zip(answer.items).filter { (_, item) -> item.found != null }.mapTo(HashSet()) { it.first }
    }

    /** Removes from the phone what the server has as well. */
    public val space: Space =
        Space(database, revision, scope, directory.resolve("space.json")) { hashes -> answered { api.kept(hashes) } }

    /** What of the phone's gallery may go once it is hidden here. */
    public val hiddenCopies: HiddenCopies = HiddenCopies { hashes -> answered { api.kept(hashes) } }

    /** What the server draws of an edit. */
    public val serverEditing: ServerLevel = ServerLevel(api, directory.resolve("editing"), ServerInfo::editing)

    /** By what the server narrows a search. */
    public val serverSearching: ServerLevel = ServerLevel(api, directory.resolve("searching"), ServerInfo::searching)

    /** Whether it copies photos and videos to pass on. */
    public val serverCopying: ServerLevel = ServerLevel(api, directory.resolve("copying"), ServerInfo::copying)

    /** What links to albums can do on the server. */
    public val serverLinking: ServerLevel = ServerLevel(api, directory.resolve("linking"), ServerInfo::linking)

    /** What it finds in photos. */
    public val serverFinding: ServerLevel =
        ServerLevel(api, directory.resolve("finding")) {
            when {
                !it.subjects -> 0
                it.persons -> FINDS_PERSONS
                it.sky -> FINDS_SKY
                else -> FINDS_SUBJECTS
            }
        }

    /** What [view] shows of [scope], as far as it is about the [subject], and again whenever that may have changed. */
    public fun timeline(
        view: TimelineView,
        scope: Scope = Scope.ALL,
        subject: Subject = Subject.ANY,
    ): Flow<Timeline> = followingOf(subject) { readTimeline(it, view, scope, subject) }

    /** The places of what the library shows of [scope], and again whenever they may have changed. */
    public fun places(scope: Scope): Flow<List<PlaceSummary>> = following { readPlaces(it, scope) }

    /**
     * The collections of what the library shows of [scope], and again whenever they may have changed. To gather them takes
     * a moment in a large library, so what was gathered last comes first.
     */
    public fun collections(scope: Scope): Flow<Collections> =
        following { readCollections(it, scope) }
            .onEach { if (it.all != null) gathered[scope] = it }
            .onStart { gathered[scope]?.let { emit(it) } }
            .distinctUntilChanged()

    private val gathered = ConcurrentHashMap<Scope, Collections>()

    /** Whether it is known of each photo to which collections it belongs. */
    public val knowsCollections: Flow<Boolean> =
        revision
            .map { database.look(::knowsCollections) }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /** Whether the server recognises what photos show, as far as it has told. */
    public val recognises: Flow<Boolean> =
        revision
            .map { database.look(::tellsContents) }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /** Whether the server knows stars and keywords, as far as it has told. */
    public val tellsLabels: Flow<Boolean> =
        revision
            .map { database.look(::tellsLabels) }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /** The keywords of what the library shows, the one with the most photos first, and again whenever they changed. */
    public val keywords: Flow<List<String>> = following(read = ::readKeywords).distinctUntilChanged()

    /** Whether everything the server has is here, which it is not either while all of it arrives anew. */
    public val hasEverything: Flow<Boolean> =
        revision
            .map { database.look(::hasEverything) }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /**
     * Asks the server how far it is with recognising what the photos of [scope] show; null from one that does not. Fails
     * with an [ApiException] when it cannot be asked.
     */
    public suspend fun recognition(scope: Scope): Recognition? =
        unlessMissing { api.get<Recognition>("api/collections/progress", mapOf("scope" to scope.key)) }

    /** What the user pinned, in their order; null while the server is not known to have pins. */
    public val pins: Flow<List<Pin>?> =
        revision
            .map { database.look(::readPins) }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /** What the user pinned as far as [scope] shows it, and again whenever something about it changed; null as [pins]. */
    public fun pinned(scope: Scope): Flow<List<Pinned>?> =
        following(ofPeople = true) { readPinned(it, scope) }.distinctUntilChanged()

    /** The trips of which [scope] shows something, the latest first, hidden ones too, and again when they changed. */
    public fun trips(scope: Scope): Flow<List<Trip>> = following { readTrips(it, scope) }.distinctUntilChanged()

    /** The memories of [day] in what the library shows of [scope], the latest year first, and again when they changed. */
    public fun memories(
        day: LocalDate,
        scope: Scope,
    ): Flow<List<Memory>> = following { readMemories(it, day, scope) }.distinctUntilChanged()

    /** What belongs to the memory of [day] in [year], and again whenever that may have changed. */
    public fun memory(
        day: LocalDate,
        year: Int,
        scope: Scope,
    ): Flow<Timeline> = following { readMemory(it, day, year, scope) }

    /** What [day] has to show at a glance, and again when that changed. */
    public fun glimpse(day: LocalDate): Flow<Glimpse> = following { readGlimpse(it, day) }.distinctUntilChanged()

    /** The user's albums and those shared with them, the newest first, and again whenever something about them changed. */
    public fun albums(): Flow<List<Album>> = following(read = ::readAlbums).distinctUntilChanged()

    /** The assets a search found by the [ids] the server has for them, and again whenever they may have changed. */
    public fun found(
        ids: List<String>,
        query: SearchQuery,
    ): Flow<Found> = following { readFound(it, ids, query) }

    /** The photos with these [keys] in their order, and again whenever something about them may have changed. */
    public fun compared(keys: List<Long>): Flow<Compared> = following { readCompared(it, keys) }

    /**
     * Asks the server for the photo with this [key] and those of the same subject taken around it, and answers with
     * the keys of those that have arrived here, in the order they were taken. Null from a server that does not look for
     * them. Fails with an [ApiException] when it cannot be asked or the photo is gone.
     */
    public suspend fun nearby(key: Long): List<Long>? {
        val id = idOf(key) ?: return listOf(key)
        val photos =
            try {
                answered { api.get<List<NearbyPhoto>>("api/assets/$id/nearby") }
            } catch (e: ApiException.Refused) {
                if (e.code == "not_found") return null
                throw e
            }
        return withContext(Dispatchers.IO) { database.look { connection -> keysOf(connection, photos.map { it.id }) } }
    }

    /** What the filters of [query] leave, by time and whatever its text is, and again whenever that may have changed. */
    public fun matching(query: SearchQuery): Flow<Timeline> = followingOf(query.subject) { readMatching(it, query) }

    /**
     * The stack of the asset with this [key] as [view] shows it of [scope] and the [subject], and again whenever it may
     * have changed; null when it is in none.
     */
    public fun stack(
        key: Long,
        view: TimelineView,
        scope: Scope = Scope.ALL,
        subject: Subject = Subject.ANY,
    ): Flow<Stack?> =
        revisions(ofPeople = subject.people.isNotEmpty())
            .map { database.look { connection -> readStack(connection, key, view, scope, subject) } }
            .flowOn(Dispatchers.IO)

    /** What [view] shows of the assets with these [keys], each together with all of its stack. */
    public suspend fun withStacks(
        keys: LongArray,
        view: TimelineView,
        scope: Scope = Scope.ALL,
        subject: Subject = Subject.ANY,
    ): Timeline = withContext(Dispatchers.IO) { database.look { readWithStacks(it, keys, view, scope, subject) } }

    /** The people of [scope], and again whenever something about them changed. */
    public fun people(scope: Scope): Flow<People> =
        following(ofPeople = true) { readPeople(it, scope) }.distinctUntilChanged()

    /** The person with this [id], and again whenever something about them changed; null while there is none. */
    public fun person(id: String): Flow<PersonSummary?> =
        revisions(ofPeople = true)
            .map { database.look { connection -> readPerson(connection, id) } }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /** The faces of the person with this [id] that may stand for them, the largest first. */
    public suspend fun facesOf(id: String): List<Face> =
        withContext(Dispatchers.IO) { database.look { readFacesOf(it, id) } }

    /** The faces in the asset with this [key], and again whenever they changed. */
    public fun faces(key: Long): Flow<List<SeenFace>> =
        revisions(ofPeople = true)
            .map { database.look { connection -> readFaces(connection, key) } }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /**
     * Asks the server whether it looks for faces, which [people] says from then on, and how many questions it has about
     * the people of [scope]. Fails with an [ApiException] when it cannot be asked.
     */
    public suspend fun askAboutPeople(scope: Scope): Int {
        val answer = unlessMissing { api.get<PeopleAnswer>("api/people", mapOf("scope" to scope.key)) }
        val changed =
            withContext(Dispatchers.IO) {
                // A server that knows nothing of people does not look for them either.
                database.write { keepFindsFaces(it, answer?.enabled == true) }
            }
        if (changed) peopleRevision.update { it + 1 }
        return answer?.suggestionCount ?: 0
    }

    /** The revision of what is read, also of people and faces if it is [ofPeople]. */
    private fun revisions(ofPeople: Boolean): Flow<Long> =
        if (ofPeople) combine(revision, peopleRevision, Long::plus) else revision

    private fun <T> followingOf(
        subject: Subject,
        read: (SQLiteConnection) -> T,
    ) = following(ofPeople = subject.people.isNotEmpty(), read)

    /** What [read] finds, and again whenever that may have changed. */
    private fun <T> following(
        ofPeople: Boolean = false,
        read: (SQLiteConnection) -> T,
    ): Flow<T> =
        revisions(ofPeople)
            .transform {
                val started = TimeSource.Monotonic.markNow()
                emit(database.scan(read))
                // A first sync changes the store many times a second, and a large timeline takes a while to read.
                delay(maxOf(LEAST_PAUSE, started.elapsedNow() * 2))
            }.flowOn(Dispatchers.IO)

    /** Whether the user is a member of the shared library. */
    public val hasSharedLibrary: Flow<Boolean> =
        revision
            .map { database.look { connection -> sharedLibrary(connection) != null } }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /** The asset with this key, and again whenever something about it changed; null while the store has none. */
    public fun asset(key: Long): Flow<Asset?> =
        revision
            .map {
                database
                    .look { connection ->
                        readAsset(connection, key)?.copy(versions = readVersions(connection, key, painter::isSame))
                    }?.let(::told)
            }.distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /** Only the painter knows the looks there are. */
    private fun told(asset: Asset): Asset {
        val colour = asset.edit?.takeIf { asset.isRedrawn && it.isAdjusted }?.colour ?: return asset
        return if (painter.knows(colour)) asset else asset.copy(lacksLight = true)
    }

    /** What the library holds of the files with these SHA-256 [hashes], in or out of the trash. */
    public suspend fun known(hashes: List<String>): Map<String, KnownFile> =
        withContext(Dispatchers.IO) { database.look { readKnown(it, hashes) } }

    /**
     * The file with a rendition of an asset, fetched when the phone does not have it and [fetch] allows; null when
     * there is none, such as before the server made it. An edit the server has yet to draw is drawn here, which takes
     * a picture without it. Fails with an [ApiException] when the server cannot be asked.
     */
    public suspend fun image(
        key: Long,
        rendition: Rendition,
        fetch: Boolean = true,
    ): File? =
        withContext(Dispatchers.IO) {
            if (key >= ALBUM_KEYS) return@withContext obtain(database.look { wantedOfAlbum(it, key, rendition) }, fetch)
            val drawing = database.look { readDrawing(it, key) }
            if (drawing != null) {
                drawn(key, drawing, rendition, fetch)
            } else {
                obtain(database.look { wantedOfShown(it, key, rendition) }, fetch)
            }
        }

    /** A rendition of the file the photo with this [key] is made from, without its edit, as [image] has it. */
    public suspend fun unedited(
        key: Long,
        rendition: Rendition,
        fetch: Boolean = true,
    ): File? = withContext(Dispatchers.IO) { obtain(database.look { wantedOfFile(it, key, rendition) }, fetch) }

    /**
     * The thumbnail of the photo with this [key] without its edit, by which the server fits looks to it. Null when there
     * is no such photo, or without [fetch] none here. Fails with an [ApiException] when the server cannot be asked, and
     * with its `not_ready` while it is still making one.
     */
    public suspend fun thumbnailOfFile(
        key: Long,
        fetch: Boolean,
    ): File? =
        withContext(Dispatchers.IO) {
            val wanted = database.look { wantedOfFile(it, key, Rendition.THUMBNAIL) } ?: return@withContext null
            kept(wanted) ?: if (fetch) answered { fetchExisting(wanted) } else null
        }

    /**
     * A rendition of the photo with this [key] as it was taken, as [image] has that of what it shows; null when it shows
     * as that. Some are made when somebody first asks for them, for which this waits about a minute.
     */
    public suspend fun original(
        key: Long,
        rendition: Rendition,
        fetch: Boolean = true,
    ): File? =
        withContext(Dispatchers.IO) {
            val wanted = database.look { wantedOfOriginal(it, key, rendition) } ?: return@withContext null
            kept(wanted) ?: if (fetch) fetchOnceMade(wanted) else null
        }

    /**
     * The photo with this [key] without its edit, upright and in full size, as a JPEG for a phone that cannot read its
     * file. The server makes it when it is first asked for, which is waited for as [original] does; null when it cannot.
     */
    public suspend fun fullSize(
        key: Long,
        fetch: Boolean = true,
    ): File? =
        withContext(Dispatchers.IO) {
            val wanted = database.look { wantedInFull(it, key) } ?: return@withContext null
            media.findFull(wanted.file, wanted.version) ?: if (fetch) {
                val request = Request.Builder().url(api.url(wanted.path, wanted.query)).build()
                fetchOnceMade(wanted.file) {
                    download(request) { media.writeFull(wanted.file, wanted.version, it) }
                }
            } else {
                null
            }
        }

    /**
     * The preview of the photo with this [key] without its edit in the colours the server draws edits from, waited for as
     * [fullSize] is; null when [unedited] has all of them, and from a server that knows of no other.
     */
    public suspend fun wide(
        key: Long,
        fetch: Boolean = true,
    ): File? =
        withContext(Dispatchers.IO) {
            val wanted = database.look { wantedInFull(it, key) } ?: return@withContext null
            val found =
                media.findWide(wanted.file, wanted.version)
                    ?: if (fetch) fetchOnceMade(wanted.file) { fetchWide(wanted) } else null
            found?.takeIf { it.length() > 0 }
        }

    /**
     * The light on the sensor behind the photo with this [key], as large as [wide]; null for a photo without a RAW, one
     * whose light only a later app understands, and without [fetch] when it is not here. The server is asked even then:
     * it may have developed the RAW anew. It makes the light when it is first asked for, which is waited for until the
     * caller gives up. Fails with an [ApiException] when the server cannot be asked.
     */
    public suspend fun sensorLight(
        key: Long,
        fetch: Boolean = true,
    ): SensorLight? =
        withContext(Dispatchers.IO) {
            val wanted = database.look { wantedInFull(it, key) } ?: return@withContext null
            if (!fetch) return@withContext media.findLight(wanted.file, wanted.version)
            try {
                fetchLight(wanted)
            } catch (e: ApiException.Refused) {
                if (e.status == 404) null else throw e
            }
        }

    private suspend fun fetchLight(wanted: WantedInFull): SensorLight? {
        val answer = onceMade({}) { answered { api.get<SensorAnswer>(wanted.light) } }
        if (answer.state == "refused") {
            media.dropLight(wanted.file, wanted.version)
            return SensorLight.Refused
        }
        if (answer.state != "ready" || answer.process != RAW_PROCESS) return null
        val rendering = answer.rendering?.toString() ?: return null
        media.findLight(wanted.file, wanted.version)?.takeIf { it.rendering == rendering }?.let { return it }
        val request = Request.Builder().url(api.url("${wanted.light}/picture", wanted.query)).build()
        val picture =
            onceMade({}) {
                answered { download(request) { media.writeLight(wanted.file, wanted.version, it) } }
            }
        val said = media.writeRendering(wanted.file, wanted.version, rendering)
        val isThere = listOf(picture, said).mapNotNull { pictures.whileThere(Pictured.OWN, wanted.file, it) }.size == 2
        return if (isThere) SensorLight.Found(picture, rendering) else null
    }

    private suspend fun fetchWide(wanted: WantedInFull): File {
        val request = Request.Builder().url(api.url("${wanted.path}/preview", wanted.query)).build()
        return api.exchange(request) { response ->
            media
                .writeWide(
                    wanted.file,
                    wanted.version,
                    if (response.code == HttpURLConnection.HTTP_NO_CONTENT) Buffer() else response.picture(),
                )
        }
    }

    private suspend fun fetchOnceMade(wanted: WantedFile): File? =
        fetchOnceMade(wanted.id) {
            download(requestOf(wanted)) { media.write(wanted.rendition, wanted.id, wanted.version, it) }
        }

    /** What [load] gets for the asset or file with this [id], again and again while the server is still making it. */
    private suspend fun fetchOnceMade(
        id: String,
        load: suspend () -> File,
    ): File? {
        var pause = FIRST_PAUSE
        repeat(MOST_TRIES) {
            try {
                return pictures.whileThere(Pictured.OWN, id, answered { load() })
            } catch (e: ApiException.Refused) {
                if (e.status != 404) throw e
                if (e.code != "not_ready") return null
            }
            delay(pause)
            pause = minOf(pause * 1.5, LONGEST_PAUSE)
        }
        return null
    }

    private suspend fun obtain(
        wanted: WantedFile?,
        fetch: Boolean,
    ): File? = wanted?.let { kept(it) ?: if (fetch) fetch(it) else null }

    private fun kept(wanted: WantedFile) =
        if (wanted.shared == null) {
            media.find(wanted.rendition, wanted.id, wanted.version)
        } else {
            media.findShared(wanted.rendition, wanted.id, wanted.version)
        }

    /**
     * The photo with this [key] in a [state] it had or could have, as a JPEG the way [image] has the preview of what it
     * shows. Null when the phone cannot draw that. Without [fetch] it is drawn only from what the phone has. Fails with
     * an [ApiException] when what it takes cannot be had from the server.
     */
    public suspend fun drawnAs(
        key: Long,
        state: PhotoState,
        fetch: Boolean = true,
    ): ByteArray? =
        withContext(Dispatchers.IO) {
            val settings = state.settings
            if (!settings.isKnown || (settings.isAdjusted && !painter.knows(settings.colour))) return@withContext null
            // The picture would lack them.
            val hasTable = settings.table?.let { presets.table(it, fetch) != null } ?: true
            val hasMaps = settings.maps.all { subjectMaps.map(key, it, fetch) != null }
            if (!hasTable || !hasMaps) return@withContext null
            val redrawn =
                settings.run { Redrawn(edit, isOfFile = true, light, masks, retouch, table, maps, isFromLight) }
            painted(key, redrawn, Rendition.PREVIEW, fetch)
        }

    private suspend fun drawn(
        key: Long,
        drawing: Drawing,
        rendition: Rendition,
        fetch: Boolean,
    ): File? {
        media.find(rendition, drawing.id, drawing.version)?.let { return it }
        val picture = painted(key, drawing.redrawn, rendition, fetch) ?: return null
        return try {
            val file = media.write(rendition, drawing.id, drawing.version, Buffer().write(picture))
            pictures.whileThere(Pictured.OWN, drawing.id, file)
        } catch (_: IOException) {
            // The phone is full, which the sync tells.
            null
        }
    }

    /** The photo with this [key] as [redrawn] says, as a JPEG; null for what it cannot be drawn from. */
    private suspend fun painted(
        key: Long,
        redrawn: Redrawn,
        rendition: Rendition,
        fetch: Boolean,
    ): ByteArray? {
        // The server draws it in full.
        val side = rendition.side ?: return null
        val sources =
            database.look { connection ->
                redrawn.sourcesFor(rendition).mapNotNull {
                    if (redrawn.isOfFile) wantedOfFile(connection, key, it) else wantedOfShown(connection, key, it)
                }
            }
        val own = if (redrawn.isOfFile) phone.unedited(key) else null
        val table = redrawn.table?.let { sha256 -> database.look { readTable(it, sha256) } }
        val maps = redrawn.maps.associateWith { sha256 -> database.look { readMap(it, sha256) } ?: return null }
        val longest = database.look { readAsset(it, key) }?.file?.run { maxOf(width ?: 0, height ?: 0) } ?: 0
        val sensor =
            if (redrawn.isFromLight) {
                database.look { wantedInFull(it, key) }?.run { media.findLight(file, version) }
            } else {
                null
            }
        val light = redrawn.light?.let { EditLight(it, table, redrawn.masks, longest, sensor, maps) }

        suspend fun paint(file: File?) = file?.let { painter.draw(it, redrawn.retouch, redrawn.edit, light, side) }

        suspend fun paintOwn() = own?.let { painter.draw(it, redrawn.retouch, redrawn.edit, light, side) }

        // The server draws light and colour from all colours there are, and so does the editor that was just open.
        val takesWide = light != null && redrawn.isOfFile
        return (if (takesWide) paint(wide(key, fetch = false)) else null)
            ?: (if (takesWide && own != null && painter.isWide(own)) paintOwn() else null)
            ?: paint(sources.firstNotNullOfOrNull(::kept))
            ?: paintOwn()
            ?: paint(obtain(sources.firstOrNull(), fetch))
    }

    /**
     * The file with the picture of the face with this [key], fetched as [image] is; null when there is none, such as
     * after the face was deleted.
     */
    public suspend fun faceImage(
        key: Long,
        fetch: Boolean = true,
    ): File? =
        withContext(Dispatchers.IO) {
            val (id, version) = database.look { readFace(it, key) } ?: return@withContext null
            media.findFace(id, version) ?: if (fetch) fetchFace(id, version) else null
        }

    /** Where to cut out the face with this [key], while the server does not know of its place; null once it does. */
    public suspend fun cutOut(key: Long): CutOut? =
        withContext(Dispatchers.IO) { database.look { readCutOut(it, key) } }

    private suspend fun fetchFace(
        id: String,
        version: Int,
    ): File? {
        val request = Request.Builder().url(api.url("api/faces/$id/thumbnail")).build()
        val file = unlessMissing { download(request) { media.writeFace(id, version, it) } } ?: return null
        return pictures.whileThere(Pictured.FACES, id, file)
    }

    private fun requestOf(wanted: WantedFile) = Request.Builder().url(api.url(wanted.path, wanted.query)).build()

    /** One of the user's own libraries; fails when it is not there. */
    private suspend fun fetchExisting(wanted: WantedFile): File? =
        pictures.whileThere(
            Pictured.OWN,
            wanted.id,
            download(requestOf(wanted)) { media.write(wanted.rendition, wanted.id, wanted.version, it) },
        )

    private suspend fun fetch(wanted: WantedFile): File? {
        if (wanted.shared == null) {
            return unlessMissing { fetchExisting(wanted) }
        }
        val file =
            unlessMissing {
                download(requestOf(wanted)) { media.writeShared(wanted.rendition, wanted.id, wanted.version, it) }
            } ?: return null
        return pictures.whileThere(Pictured.SHARED, wanted.id, file)
    }

    private suspend fun download(
        request: Request,
        write: (BufferedSource) -> File,
    ): File = api.exchange(request) { response -> write(response.picture()) }

    private fun Response.picture(): BufferedSource {
        // What a hotel's sign-in page answers must not be kept as the photo.
        if (body.contentType()?.type != "image") throw ApiException.Unexpected(code)
        return body.source()
    }

    /** What [ask] gets for something the user opened; null when the server says there is no such thing. */
    private suspend fun <T : Any> unlessMissing(ask: suspend () -> T?): T? =
        try {
            answered(ask)
        } catch (e: ApiException.Refused) {
            if (e.status == 404) null else throw e
        }

    /** What [ask] gets for something the user opened, which may also show that the device was signed out. */
    private suspend fun <T> answered(ask: suspend () -> T): T =
        try {
            ask()
        } catch (e: ApiException.Refused) {
            if (e.code == "unauthenticated") report(e)
            throw e
        }

    /**
     * Writes the file that [asset] shows to [target], from the server unless the phone has it already, and tells
     * [onBytes] how much is there. False when the server does not have it any more. Fails with an [ApiException] when
     * the server does not give all of it, and with [NoRoom] when the phone cannot keep it; then nothing is left of it.
     */
    public suspend fun save(
        asset: Asset,
        target: File,
        onBytes: (Long) -> Unit,
    ): Boolean =
        withContext(Dispatchers.IO) {
            var whole = false
            try {
                whole =
                    saveKept(asset, target, onBytes) || unlessMissing { saveFetched(asset, target, onBytes) } != null
                whole
            } finally {
                if (!whole) target.delete()
            }
        }

    private suspend fun saveKept(
        asset: Asset,
        target: File,
        onBytes: (Long) -> Unit,
    ): Boolean {
        val kept =
            try {
                image(asset.key, Rendition.ORIGINAL, fetch = false)?.inputStream()
            } catch (_: IOException) {
                // The cache let go of it just now.
                null
            } ?: return false
        kept.use { copy(it, target, onBytes) }
        return true
    }

    private suspend fun saveFetched(
        asset: Asset,
        target: File,
        onBytes: (Long) -> Unit,
    ): Unit? {
        val id = idOf(asset.key) ?: return null
        val address = api.url("api/assets/$id/resources/${asset.shown.id}/original")
        return api.exchange(Request.Builder().url(address).build()) { response ->
            copy(response.body.byteStream(), target, onBytes)
            // What a hotel's sign-in page answers is not the file.
            if (target.length() != asset.shown.size) throw ApiException.Unexpected(response.code)
        }
    }

    /**
     * Writes the part that the trimmed video [asset] shows to the file that [target] has for its media type, and tells
     * [onBytes] how much is there. The server makes it when somebody first asks: until then this tells [onWaiting] and
     * asks again for as long as it is not cancelled, after the server has heard of the trim. Null when the server does
     * not have the video any more. Fails as [save] does.
     */
    public suspend fun savePart(
        asset: Asset,
        target: (String) -> File,
        onWaiting: () -> Unit,
        onBytes: (Long) -> Unit,
    ): SavedFile? =
        withContext(Dispatchers.IO) {
            val id = idOf(asset.key) ?: return@withContext null
            if (database.look { isTrimQueued(it, id) }) {
                onWaiting()
                deliver()
            }
            val request = Request.Builder().url(api.url("api/assets/$id/trimmed")).build()
            unlessGone {
                try {
                    onceMade(onWaiting) { fetchPart(request, target, onBytes) }
                } catch (e: ApiException.Refused) {
                    // Somebody else has the whole show again, which the next try is to know.
                    if (e.code == "not_trimmed") refresh()
                    throw e
                }
            }
        }

    private suspend fun fetchPart(
        request: Request,
        target: (String) -> File,
        onBytes: (Long) -> Unit,
    ): SavedFile =
        api.exchange(request) { response ->
            val type = response.body.contentType()
            // What a hotel's sign-in page answers is not the file.
            if (type?.type != "video") throw ApiException.Unexpected(response.code)
            val mimeType = "${type.type}/${type.subtype}"
            val file = target(mimeType)
            var whole = false
            try {
                copy(response.body.byteStream(), file, onBytes)
                whole = true
            } finally {
                if (!whole) file.delete()
            }
            SavedFile(file, mimeType)
        }

    /** What [ask] gets once the server has made it, which refuses with `not_ready` before; says so to [onWaiting]. */
    private suspend fun <T> onceMade(
        onWaiting: () -> Unit,
        ask: suspend () -> T,
    ): T {
        var pause = FIRST_PAUSE
        while (true) {
            try {
                return ask()
            } catch (e: ApiException.Refused) {
                if (e.code != "not_ready") throw e
            }
            onWaiting()
            delay(pause)
            pause = minOf(pause * 1.5, LONGEST_WAIT)
        }
    }

    /** What [ask] gets for something the user opened; null when the server says that its asset is gone. */
    private suspend fun <T : Any> unlessGone(ask: suspend () -> T?): T? =
        try {
            answered(ask)
        } catch (e: ApiException.Refused) {
            if (e.code == "asset_not_found") null else throw e
        }

    /** What the user may know of the picture with this [key], which is seen through an album; null once it is not. */
    public fun sharedPicture(key: Long): Flow<SharedPicture?> =
        revision
            .map { database.look { connection -> readSharedPicture(connection, key) } }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /**
     * Writes the file of the picture with this [key], which is seen through an album that allows it, into [directory],
     * as [save] does, and answers with it; null when the album does not show it any more. While the server makes it, as
     * it does the part of a trimmed video, this tells [onWaiting] and goes on as [savePart] does.
     */
    public suspend fun saveShared(
        key: Long,
        directory: File,
        onWaiting: () -> Unit,
        onBytes: (Long) -> Unit,
    ): SavedFile? =
        withContext(Dispatchers.IO) {
            val picture = database.look { albumPicture(it, key) } ?: return@withContext null
            val request = Request.Builder().url(api.url("${picture.path}/original")).build()
            val target = directory.resolve("partial")
            try {
                unlessGone {
                    onceMade(onWaiting) {
                        api.exchange(request) { response ->
                            // What a hotel's sign-in page answers is not the file.
                            val name = attachmentName(response.header("Content-Disposition"))
                            if (name == null) throw ApiException.Unexpected(response.code)
                            copy(response.body.byteStream(), target, onBytes)
                            val file = directory.resolve(name)
                            if (!target.renameTo(file)) throw NoRoom(IOException("cannot write $file"))
                            SavedFile(file, response.body.contentType()?.let { "${it.type}/${it.subtype}" })
                        }
                    }
                }
            } finally {
                target.delete()
            }
        }

    /** The links to an album, the newest first. The phone keeps none, so all about them needs the server. */
    public suspend fun albumLinks(album: String): List<AlbumLink> = answered { api.albumLinks(album) }

    /** Makes a link to an album and answers with its address, which nobody can look up later. */
    public suspend fun createAlbumLink(
        album: String,
        link: NewAlbumLink,
    ): String = answered { api.createAlbumLink(album, link) }

    public suspend fun changeAlbumLink(
        album: String,
        link: String,
        change: AlbumLinkChange,
    ): Unit = answered { api.changeAlbumLink(album, link, change) }

    /** Ends a link for good, also for those who opened it before. */
    public suspend fun revokeAlbumLink(
        album: String,
        link: String,
    ): Unit = answered { api.revokeAlbumLink(album, link) }

    /** Whether an admin lets links to albums take photos of guests. */
    public suspend fun guestsMayAdd(): Boolean = answered { api.guestSummary().enabled }

    private val requests =
        object : Requests {
            override val scope = this@Library.scope

            override suspend fun <T> answered(ask: suspend () -> T): T = this@Library.answered(ask)

            override suspend fun refresh() = this@Library.refresh()
        }

    /** Whom the user shares with and what they did. */
    public val household: Household = Household(api, requests, database, revision)

    /** Whom the user's albums are shared with. */
    public val albumMembers: AlbumMembers = AlbumMembers(api, requests, userId)

    /** What can be laid on the light and colour of photos. */
    public val presets: Presets = Presets(api, requests, database, revision) { revision.update { it + 1 } }

    /** Where the subjects of photos are. */
    public val subjectMaps: SubjectMaps = SubjectMaps(api, requests, database)

    /** What the user's smart albums show. */
    public val albumRules: AlbumRules = AlbumRules(api, requests, database) { command(it) }

    /** Copies of photos and videos to pass on. */
    public val copies: Copies = Copies(api, requests, database, directory.resolve("copies.json"), ::deliver)

    /** Asks the server for what the files of an asset say beyond what is synced; null when it has no such asset. */
    public suspend fun metadata(key: Long): Metadata? {
        val id = idOf(key) ?: return null
        return unlessMissing { api.get<Metadata>("api/assets/$id") }
    }

    /**
     * Asks the server for the text in the photo with this [key], in the order one reads it and where the photo shows it,
     * or where the [original] has it. The words that [find] looks for are marked. There is none in a photo the server
     * does not have, and from a server that reads no text. Fails with an [ApiException] when it cannot be asked.
     */
    public suspend fun text(
        key: Long,
        find: String? = null,
        original: Boolean = false,
    ): List<TextLine> =
        seenIn(key, original, List<TextLine>::shownIn) { id, query ->
            val asked = query + listOfNotNull(find?.let { "find" to it })
            api.get<AssetText>("api/assets/$id/text", asked).lines
        }

    /** Asks for the QR codes in a photo, as [text] does for what is written there. */
    public suspend fun codes(
        key: Long,
        original: Boolean = false,
    ): List<PhotoCode> =
        seenIn(key, original, List<PhotoCode>::shownIn) { id, query ->
            api.get<AssetCodes>("api/assets/$id/codes", query).codes
        }

    /** What to [ask] of a photo by its id, and where an edit that the phone draws itself shows it. */
    private suspend fun <T : Any> seenIn(
        key: Long,
        original: Boolean,
        shownIn: List<T>.(PhotoEdit, PhotoSize) -> List<T>,
        ask: suspend (String, Map<String, String>) -> List<T>,
    ): List<T> {
        val photo = withContext(Dispatchers.IO) { database.look { readTextOf(it, key) } } ?: return emptyList()
        val edit = photo.drawn.takeUnless { original }
        if (edit != null && photo.size == null) return emptyList()
        val query = if (original || edit != null) mapOf("original" to "true") else emptyMap()
        val seen = unlessMissing { ask(photo.id, query) }.orEmpty()
        return if (edit == null || photo.size == null) seen else seen.shownIn(edit, photo.size)
    }

    /** What to play of the video with this [key], and again whenever that changes. */
    public fun extent(key: Long): Flow<VideoExtent> =
        revision
            .map { database.look { connection -> readExtent(connection, key) } }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /**
     * This [extent] of the video of an asset for one player, which loads through [calls] and decodes [codecs]: its
     * light version, unless the [original] is wanted. Null when there is nothing to play.
     */
    public suspend fun video(
        key: Long,
        codecs: Set<VideoCodec>,
        original: Boolean = false,
        extent: VideoExtent = VideoExtent(),
    ): VideoFile? {
        val shared = withContext(Dispatchers.IO) { database.look { albumPicture(it, key) } }
        // An album shows of a trimmed video its part alone, and says nothing of a whole.
        if (shared != null) return api.videoOf(shared.path, codecs, original)
        val id = idOf(key) ?: return null
        return api.videoOf("api/assets/$id", codecs, original, extent)
    }

    /** Whether the player that plays [video] has its light version and could play the original as well. */
    public suspend fun standsInForOriginal(video: VideoFile): Boolean {
        if (!video.isLight) return false
        val request =
            Request
                .Builder()
                .url(video.best)
                .header("Range", "bytes=0-0")
                .build()
        return try {
            api.exchange(request) { it.header("Elea-Has-Light-Version") != null }
        } catch (_: ApiException) {
            false
        }
    }

    /**
     * Asks the server for up to [limit] assets that show what [query] describes, from the one numbered [offset] on.
     * Fails with an [ApiException] when the server cannot be asked or does not search.
     */
    public suspend fun search(
        query: SearchQuery,
        offset: Int,
        limit: Int,
    ): SearchPage {
        val answer =
            answered { api.send<JsonObject, SearchAnswer>("POST", "api/search", query.body(offset, limit)) }
        return answer.page()
    }

    private val searches = MutableStateFlow(0L)

    /** What was searched for on this phone, the latest first. */
    public val recentSearches: Flow<List<String>> =
        searches.map { database.look(::readRecentSearches) }.flowOn(Dispatchers.IO)

    public suspend fun rememberSearch(text: String): Unit = changeSearches { rememberSearch(it, text) }

    public suspend fun forgetSearch(text: String): Unit = changeSearches { forgetSearch(it, text) }

    private suspend fun changeSearches(change: (SQLiteConnection) -> Unit) =
        withContext(Dispatchers.IO) {
            try {
                database.write(change)
                searches.update { it + 1 }
            } catch (_: SQLiteException) {
                // The phone is full, which the sync tells; a search is no worse for not being remembered.
            }
        }

    /**
     * The file with a [tile] of the map in this [look]. The server draws it; the phone keeps it and shows an old one when
     * there is no newer one to be had. Without [fetch], null unless the phone has one that is not old. Fails with
     * an [ApiException] when there is none.
     */
    public suspend fun tile(
        tile: Tile,
        look: TileLook,
        fetch: Boolean = true,
    ): File? =
        withContext(Dispatchers.IO) {
            val kept = media.find(tile, look)
            if (kept != null && !media.isOld(tile, look)) return@withContext kept
            if (!fetch) return@withContext null
            val request = Request.Builder().url(api.url("api/map/tiles/${tile.path}", look.query)).build()
            try {
                answered { download(request) { media.write(tile, look, it) } }
            } catch (e: ApiException) {
                kept ?: throw e
            }
        }

    /** Sends the requests of a video player, signed in as the user. */
    public val calls: Call.Factory get() = api.calls

    private suspend fun idOf(key: Long): String? =
        withContext(Dispatchers.IO) {
            database
                .look { it.query("SELECT id FROM assets WHERE key = ?", key) { row -> row.getText(0) } }
                .firstOrNull()
        }

    /**
     * Changes the assets with these keys, all or none: at once in the store, and on the server as soon as it can be
     * reached, in the order changes were made, also after the app was closed. Says whether that was possible, else
     * [refused] says why not.
     */
    public suspend fun change(
        change: Change,
        keys: LongArray,
    ): Boolean = enqueue { changes.enqueue(change, keys) }

    /**
     * What hiding the assets with these [keys] comes to. How many disappear for others only the server knows, which may
     * be out of reach.
     */
    public suspend fun hidingFacts(keys: LongArray): HidingFacts =
        withContext(Dispatchers.IO) {
            val ids = database.look { shownIds(it, keys) }
            val facts = database.look { readHidingFacts(it, ids) }
            val leaving =
                try {
                    answered { api.leavingAlbumsWith(ids) }
                } catch (_: ApiException) {
                    null
                }
            facts.copy(leavingAlbums = leaving)
        }

    /**
     * Hides the assets with these [keys] from the user, as [change] changes assets, with the rest of their stacks and what
     * has the same file. Nothing of them stays on this phone but the files of its gallery. Says what takes it back; null
     * when it changed nothing, or was not possible, about which [refused] tells.
     */
    public suspend fun hide(keys: LongArray): Hiding? {
        var hiding: Hiding? = null
        enqueue {
            hiding = changes.hide(keys)
            hiding != null
        }
        if (hiding != null) {
            scope
                .async {
                    withContext(Dispatchers.IO) {
                        pictures.note(Pictured.FACES, Pictured.OWN)
                        pictures.dropGone()
                    }
                }.await()
        }
        return hiding
    }

    /** Takes [hiding] back, also after the server took it, which allows that for a few minutes. */
    public suspend fun undo(hiding: Hiding): Boolean =
        enqueue {
            changes.enqueue(hiding)
            true
        }

    /**
     * Gives the asset with this [key] another caption, as [change] does; none if nothing is left of [caption] without
     * what is around it.
     */
    public suspend fun setCaption(
        key: Long,
        caption: String,
    ): Boolean = enqueue { changes.caption(key, captionOf(caption).ifEmpty { null }) }

    /** Gives the asset with this [key] so many [stars] of [PhotoLabels.STARS], or none, as [change] does. */
    public suspend fun rate(
        key: Long,
        stars: Int?,
    ): Boolean = enqueue { changes.rate(key, stars) }

    /** Gives the asset with this [key] a [keyword], which is one of [keywordOf], or takes it away, as [change] does. */
    public suspend fun label(
        key: Long,
        keyword: String,
        belongs: Boolean,
    ): Boolean = enqueue { changes.label(key, keyword, belongs) }

    /** What the assets with these [keys] have for stars and keywords. */
    public suspend fun labels(keys: LongArray): LabelShares =
        withContext(Dispatchers.IO) { database.look { readLabelShares(it, keys) } }

    /** Changes the stars and keywords of the assets with these [keys], as [change] does; null when nothing changed. */
    public suspend fun relabel(
        change: LabelChange,
        keys: LongArray,
    ): LabelUndo? {
        var undo: LabelUndo? = null
        enqueue {
            undo = changes.relabel(change, keys)
            undo != null
        }
        return undo
    }

    /** Takes such a change back, also after the server took it; null when that failed, of which [refused] tells. */
    public suspend fun undo(undo: LabelUndo): LabelsRestored? {
        var restored: LabelsRestored? = null
        enqueue { changes.enqueue(undo).also { restored = it }.back > 0 }
        return restored
    }

    /** Has this phone show the [album] in another [order], which is no change to the album. */
    public suspend fun setOrder(
        album: String,
        order: AlbumOrder,
    ): Boolean =
        enqueue {
            changes.setOrder(album, order)
            true
        }

    /** Changes albums, all or none, as [change] does assets. */
    public suspend fun change(albumChanges: List<AlbumChange>): Boolean = enqueue { changes.enqueue(albumChanges) }

    /** Changes the pins, as [change] does assets. */
    public suspend fun change(change: PinChange): Boolean = enqueue { changes.enqueue(change) }

    /** Changes a trip, as [change] does assets. */
    public suspend fun change(change: TripChange): Boolean = enqueue { changes.enqueue(change) }

    /**
     * Changes people, as [change] does assets. Says what takes it back; null when it changed nothing, or was not
     * possible, about which [refused] tells.
     */
    public suspend fun change(change: PersonChange): PeopleUndo? = undoable { changes.enqueue(change) }

    /** Changes where faces are, as [change] does people. */
    public suspend fun change(change: FaceChange): PeopleUndo? = undoable { changes.enqueue(change) }

    private suspend fun undoable(change: () -> PeopleUndo?): PeopleUndo? {
        var undo: PeopleUndo? = null
        enqueue(ofPeople = true) {
            undo = change()
            undo != null
        }
        return undo
    }

    /** Takes a change of people back, as far as nobody changed it since, also after the server took it. */
    public suspend fun undo(undo: PeopleUndo): Boolean = enqueue(ofPeople = true) { changes.enqueue(undo) }

    /**
     * Corrects when or where the assets with these [keys] were taken, as [change] does assets. Assets without a capture
     * time are left out where there is one to go from. Says what takes it back; null when it changed nothing, or was
     * not possible, about which [refused] tells.
     */
    public suspend fun correct(
        correction: Correction,
        keys: LongArray,
    ): CorrectionUndo? {
        var undo: CorrectionUndo? = null
        enqueue {
            undo = changes.enqueue(correction, keys)
            undo != null
        }
        return undo
    }

    /** Takes a correction back, as far as nobody corrected the same since, also after the server took it. */
    public suspend fun undo(undo: CorrectionUndo): Boolean =
        enqueue {
            changes.enqueue(undo)
            true
        }

    /**
     * Says of the photos with these [keys] that they do not show [content], as [change] changes assets. Those that do not
     * already are left out. Says what takes it back; null when it changed nothing, or was not possible, about which
     * [refused] tells.
     */
    public suspend fun deny(
        content: PhotoContent,
        keys: LongArray,
    ): ContentUndo? = said { changes.deny(content, keys) }

    /** Says that the photo with this [key] [shows] just these, as [deny] does. */
    public suspend fun recognise(
        key: Long,
        shows: Set<PhotoContent>,
    ): ContentUndo? = said { changes.recognise(key, shows) }

    private suspend fun said(say: () -> ContentUndo?): ContentUndo? {
        var undo: ContentUndo? = null
        enqueue {
            undo = say()
            undo != null
        }
        return undo
    }

    /** Takes back what was said of what photos show, as far as it is so still, also after the server took it. */
    public suspend fun undo(undo: ContentUndo): Boolean = enqueue { changes.enqueue(undo) }

    /**
     * Goes back to what the files of the assets with these [keys] say about when they were taken. Only the server knows
     * what that is, and whether they were corrected at all, so nothing could show until it answers: it is asked now
     * rather than some time later. Of those it leaves out as they are gone or in the trash, [refused] tells.
     */
    public suspend fun resetTimes(keys: LongArray): ResetOutcome = reset(ofLocation = false, keys)

    /** The same of where they were taken. */
    public suspend fun resetLocations(keys: LongArray): ResetOutcome = reset(ofLocation = true, keys)

    private suspend fun reset(
        ofLocation: Boolean,
        keys: LongArray,
    ): ResetOutcome =
        scope
            .async {
                val done = ArrayList<CorrectionUndo.Done>()
                val leftOut = ArrayList<ApiException.Refused>()
                var failure: ApiException? = null
                try {
                    database.look { shownOf(it, keys) }.chunked(MAX_COMMAND_ASSETS).forEach { chunk ->
                        resetOthers(ofLocation, chunk, leftOut)?.let { done += it }
                    }
                } catch (e: ApiException) {
                    failure = e
                }
                if (done.isEmpty()) {
                    failure = failure ?: leftOut.lastOrNull { it.code != ASSETS_NOT_FOUND }
                } else {
                    leftOut.forEach { refusals.add(RefusedChange(it.code, LeftOut(null, it.assetIds.size))) }
                }
                val field = if (ofLocation) Field.LOCATION else Field.CAPTURE_TIME
                ResetOutcome(if (done.isEmpty()) null else CorrectionUndo(field, done), failure)
            }.await()

    /** Resets the [assets] but those the server says are gone or in the trash, which go to [leftOut]; null without others. */
    private suspend fun resetOthers(
        ofLocation: Boolean,
        assets: List<Pair<String, Taken>>,
        leftOut: MutableList<ApiException.Refused>,
    ): CorrectionUndo.Done? {
        var left = assets
        while (left.isNotEmpty()) {
            try {
                val command = command(resetCommand(ofLocation, left.map { it.first }))
                return database.look { doneSince(it, command, left) }
            } catch (e: ApiException.Refused) {
                val others = left.filterNot { (asset, _) -> asset in e.assetIds }
                if (!saysGone(e.code) || others.size == left.size) throw e
                leftOut += e
                left = others
            }
        }
        return null
    }

    /** When the assets with these [keys] were taken that can be corrected; null for each nobody knows that of. */
    public suspend fun moments(keys: LongArray): List<Moment?> =
        withContext(Dispatchers.IO) { database.look { shownOf(it, keys) }.map { (_, taken) -> taken.moment } }

    /**
     * Changes how the photos with these [keys] are shown, as [change] does assets. Null when it was not possible, about
     * which [refused] tells.
     */
    public suspend fun edit(
        change: EditChange,
        keys: LongArray,
    ): EditDone<EditUndo>? = edited { changes.enqueue(change, keys) }

    private suspend fun <U : Any> edited(change: () -> U?): EditDone<U>? {
        var undo: U? = null
        val isPossible =
            enqueue {
                undo = change()
                undo != null
            }
        return if (isPossible) EditDone(undo) else null
    }

    /**
     * Makes a [change] to the versions of the photo with this [key], as [change] does assets. Says whether that was
     * possible; otherwise [refused] tells why not.
     */
    public suspend fun change(
        change: VersionChange,
        key: Long,
    ): Boolean = enqueue { changes.enqueue(change, key) }

    /**
     * Copies the light and colour of the one photo among the assets with these [keys]. Says whether it has any of its own;
     * otherwise what was copied before stays.
     */
    public suspend fun copyColour(keys: LongArray): Boolean {
        val colour = withContext(Dispatchers.IO) { database.look { readColour(it, keys) } } ?: return false
        mutableCopied.value = colour
        return true
    }

    /**
     * Gives the photos with these [keys] the light and colour copied last in place of their own, as [change] does assets.
     * Null without any or when it was not possible, about which [refused] tells.
     */
    public suspend fun pasteColour(keys: LongArray): EditDone<EditUndo>? =
        copiedColour.value?.let { edit(EditChange.Paste(it), keys) }

    /** Which of the photos with these [keys] a style can be laid on. */
    public suspend fun stylable(keys: LongArray): Stylable =
        withContext(Dispatchers.IO) { database.look { stylableAmong(it, keys) } }

    /** The photo with this [key] for a style; null when there is none it could be laid on. */
    public suspend fun unstyled(key: Long): Unstyled? =
        withContext(Dispatchers.IO) { database.look { readUnstyled(it, key) } }

    /**
     * Shows [photos] with the [style] that was laid on each and queues that for the server, which lays it on them itself:
     * an `EditStyle` of the server on any photo. All or none; null when that was not possible, about which [refused]
     * tells.
     */
    public suspend fun restyle(
        photos: List<Restyled>,
        style: String,
    ): Restyling? {
        var restyling: Restyling? = null
        enqueue {
            restyling = changes.restyle(photos, style)
            (restyling as? Restyling.Done)?.undo != null
        }
        return restyling
    }

    /**
     * The edits that the photo with this [key] ever had, oldest first, in the JSON of the server; null for a photo that is
     * not there. Fails with an [ApiException] when the server cannot be asked.
     */
    public suspend fun editHistory(key: Long): String? =
        idOf(key)?.let { answered { api.get<JsonObject>("api/assets/$it/edits") }.toString() }

    /** Takes edits back, as far as the photos were not edited again since, also after the server took them. */
    public suspend fun undo(undo: EditUndo): Boolean =
        enqueue {
            changes.enqueue(undo)
            true
        }

    /**
     * Shows only [part] of the video with this [key], all of it if that is the whole, as [change] does assets. Null when
     * it was not possible, about which [refused] tells.
     */
    public suspend fun trim(
        key: Long,
        part: VideoTrim,
    ): EditDone<TrimUndo>? = edited { changes.trim(key, part) }

    /** Takes a trim back, as far as the video was not trimmed again since, also after the server took it. */
    public suspend fun undo(undo: TrimUndo): Boolean =
        enqueue {
            changes.enqueue(undo)
            true
        }

    /**
     * The trims that the video with this [key] ever had, oldest first; null for one that is not there. Fails with an
     * [ApiException] when the server cannot be asked.
     */
    public suspend fun trimHistory(key: Long): List<TrimEntry>? =
        idOf(key)?.let { answered { api.get<TrimHistory>("api/assets/$it/trims") }.entries }

    /** Asks the server for places by their [name], the likeliest first. Fails with an [ApiException] when it cannot. */
    public suspend fun placesNamed(name: String): List<KnownPlace> =
        answered { api.get<List<PlaceAnswer>>("api/places/search", mapOf("name" to name)) }.map {
            KnownPlace(it.id, Place(it.city, it.region, it.countryCode, it.de), Coordinates(it.latitude, it.longitude))
        }

    /**
     * Makes the people with the ids [others] one with [kept], who takes the first of their names without one of their
     * own. That is up to the server: it knows best what each of them is by now, and one it refused later would have to
     * be taken apart again with all that was said about them since. Fails with an [ApiException] when it cannot be
     * asked or refuses.
     */
    public suspend fun merge(
        kept: String,
        others: List<String>,
    ): PeopleUndo = PeopleUndo(PeopleUndo.Means.Commands(listOf(PeopleUndo.Done(command(mergeCommand(kept, others))))))

    /** Says that two people are not the same, about which only the server asks. Fails as [merge] does. */
    public suspend fun keepApart(
        person: String,
        other: String,
    ): PeopleUndo = PeopleUndo(PeopleUndo.Means.Commands(listOf(PeopleUndo.Done(command(apartCommand(person, other))))))

    /** Has the server do [command] now and brings what came of it; answers with the id of the command. */
    private suspend fun command(command: JsonObject): String =
        scope
            .async {
                answered {
                    deliver()
                    val id = newId()
                    api.send<JsonObject, JsonObject>("POST", "api/commands", requestOf(id, command))
                    refresh()
                    id
                }
            }.await()

    /** Waits until the server has the queued changes, which what comes now may build on. */
    private suspend fun deliver() {
        if (status.value.waiting == 0) return
        // Fails at once without a connection, and otherwise ends the pause after the last failure.
        refresh()
        if (status.value.problem == null) {
            withTimeoutOrNull(DELIVERY) { status.first { it.waiting == 0 } }?.let { return }
        }
        throw ApiException.Unreachable(IOException("changes still wait for the server"))
    }

    /**
     * What the server is not sure about the people of [scope]. Fails with an [ApiException] when it cannot be asked.
     * What this phone does not know, or the user has said something about meanwhile, is left out.
     */
    public suspend fun suggestions(scope: Scope): Suggestions {
        val answer = answered { api.get<SuggestionsAnswer>("api/people/suggestions", mapOf("scope" to scope.key)) }
        return withContext(Dispatchers.IO) { database.look { readSuggestions(it, answer) } }
    }

    /** Runs [change], which says whether it changed anything, to its end, also when whoever asked for it is gone. */
    private suspend fun enqueue(
        ofPeople: Boolean = false,
        change: () -> Boolean,
    ): Boolean =
        scope
            .async {
                try {
                    if (change()) {
                        changed(ofPeople)
                        outbox.trySend(Unit)
                    }
                    true
                } catch (e: Impossible) {
                    refusals.add(RefusedChange(e.code))
                    false
                } catch (_: SQLiteException) {
                    refusals.add(RefusedChange(code = null))
                    false
                }
            }.await()

    private fun changed(ofPeople: Boolean) {
        mutableStatus.update { it.copy(waiting = changes.waiting()) }
        (if (ofPeople) peopleRevision else revision).update { it + 1 }
    }

    /**
     * Sends queued changes one at a time. One that cannot get through now holds up those after it. After the server was
     * out of sight, an edit goes only once a sync has told what it did meanwhile. No sync waits for the queue.
     */
    private suspend fun send() {
        var failures = 0
        while (true) {
            try {
                val next = if (status.value.signedOut) null else changes.next()
                if (next?.field?.overwritesEdits == true && !catchUp()) {
                    failures += 1
                } else {
                    if (next == null) outbox.receive() else send(next)
                    failures = 0
                }
            } catch (e: ApiException) {
                report(e)
                loseSight()
                failures += 1
            } catch (_: SQLiteException) {
                mutableStatus.update { it.copy(problem = Problem.STORAGE) }
                failures += 1
            }
            if (failures > 0) withTimeoutOrNull(backoff(failures)) { outbox.receive() }
        }
    }

    private fun requestOf(
        id: String,
        command: JsonObject,
    ) = buildJsonObject {
        put("id", id)
        put("command", command)
    }

    /**
     * The change as a command this server reads: one that knows no perspective, masks, spots, eyes, light or versions refuses
     * an edit that mentions any. Null when nothing is left to say to it.
     */
    private suspend fun commandOf(next: QueuedChange): JsonObject? {
        val needed =
            if (next.tellsNames) {
                VERSIONS_SINCE
            } else if (next.field == Field.PHOTO_EDIT) {
                RAW_SINCE
            } else {
                0
            }
        // Asked again as long as it did not know all, since it may have been updated.
        if (serverEditing.level.value < needed) serverEditing.refresh()
        val level = serverEditing.level.value
        return when {
            next.field.isOfVersions && level < VERSIONS_SINCE -> null
            next.field == Field.PHOTO_EDIT -> next.command().knownTo(level)
            else -> next.command()
        }
    }

    /** Sends a change; throws when it cannot get through now. */
    private suspend fun send(next: QueuedChange) {
        // Before the change itself goes out: when the server does not say what it knows, that is no word on the change.
        val command = if (next.field == Field.SHARED) null else commandOf(next)
        try {
            when {
                next.field == Field.SHARED -> {
                    api.tell("POST", "api/assets/move", next.move())
                    changes.sent(next.id)
                }

                command == null -> {
                    refuse(next, VERSIONS_UNKNOWN)
                }

                changes.isOutdated(next) -> {
                    refuse(next, "unknown_edit")
                }

                else -> {
                    val request = requestOf(next.commandId, command)
                    val result = api.send<JsonObject, CommandResult>("POST", "api/commands", request)
                    val isUnheard = next.tellsNames && serverEditing.level.value < VERSIONS_SINCE
                    val unnamed = result.versionRefused ?: if (isUnheard) VERSIONS_UNKNOWN else null
                    if (unnamed == null) {
                        changes.sent(next.id, result.seq)
                    } else {
                        changes.sentUnnamed(next, unnamed, result.seq)?.let(refusals::add)
                        changed(ofPeople = false)
                    }
                }
            }
            mutableStatus.update { it.copy(waiting = changes.waiting()) }
        } catch (e: ApiException) {
            if (e !is ApiException.Refused || e.passes()) throw e
            refuse(next, e.code, e.assetIds)
        }
        // Brings what the server made of it, after which the change is no longer needed.
        if (status.value.waiting == 0) scope.launch { refresh() }
    }

    private fun refuse(
        change: QueuedChange,
        code: String,
        assetIds: List<String> = emptyList(),
    ) {
        val refused = changes.refused(change, code, assetIds)
        changed(change.field.isOfPeople)
        refused?.let(refusals::add)
    }

    /**
     * Keeps the library in step with the server for as long as it runs, which is while the app is in front: it syncs,
     * and again on every change the server tells of. [networks] emits when the phone gets another network, which is
     * worth a new try at once. Returns only when the server signs the device out.
     */
    public suspend fun follow(networks: Flow<Any?>) {
        coroutineScope {
            val wanted = Channel<Unit>(Channel.CONFLATED)
            val following =
                launch {
                    launch { keepSynced(wanted) }
                    networks.collectLatest {
                        wanted.trySend(Unit)
                        followEvents { wanted.trySend(Unit) }
                    }
                }
            status.first { it.signedOut }
            following.cancel()
        }
    }

    private suspend fun keepSynced(wanted: Channel<Unit>) {
        var failures = 0
        while (true) {
            refresh()
            if (status.value.problem == null) {
                failures = 0
                wanted.receive()
            } else {
                failures += 1
                withTimeoutOrNull(backoff(failures)) { wanted.receive() }
            }
        }
    }

    private suspend fun followEvents(changed: () -> Unit) {
        var failures = 0
        while (true) {
            val opened = TimeSource.Monotonic.markNow()
            var connected = false
            loseSight()
            try {
                api.changeEvents {
                    connected = true
                    changed()
                }
            } catch (e: ApiException) {
                // A stream that breaks off says nothing yet; the next try shows whether the server is still there.
                if (!connected) report(e)
            } finally {
                loseSight()
            }
            if (opened.elapsedNow() >= HEALTHY) failures = 0
            failures += 1
            delay(backoff(failures))
        }
    }

    private val requested = AtomicLong()
    private val syncing = Mutex()
    private var covered = 0L

    private val begunSyncs = AtomicLong()
    private val lastSuccess = AtomicLong()

    /** The syncs that had begun when the server was last out of sight: only a later one knows all it did by then. */
    private val lastBlind = AtomicLong()

    /** Notes that the server may do what nobody here is told of. */
    private fun loseSight() = lastBlind.set(begunSyncs.get())

    /** Syncs if that was so since the last time, and says whether the store knows what the server did by then. */
    private suspend fun catchUp(): Boolean {
        fun isDone() = lastSuccess.get() > lastBlind.get()
        if (isDone()) return true
        refresh()
        // It woke the queue, which would ask a server that syncs but takes no changes again and again without a pause.
        return isDone().also { if (it) outbox.tryReceive() }
    }

    /**
     * Brings the store up to date; [status] tells how that went. Only one sync runs at a time: whoever asks meanwhile
     * waits for one that begins after they asked.
     */
    public suspend fun refresh() {
        val request = requested.incrementAndGet()
        syncing.withLock {
            if (covered >= request || status.value.signedOut) return
            val covers = requested.get()
            val number = begunSyncs.incrementAndGet()
            mutableStatus.update { it.copy(syncing = true) }
            try {
                // What the server had before all that follows is in what follows, and no change needs to stay on top.
                val sync = changes.beginSync()
                val told =
                    coroutineScope {
                        launch { guests.count() }
                        household.inbox.fetch()
                    }
                fetchAlbums(sync)
                fetchTrips(sync)
                fetchPins(sync)
                // Once is enough: whatever comes between these two is told of by an event.
                if (pull(sync)) {
                    fetchAlbums(sync)
                    pull(sync)
                }
                told?.let(household.inbox::keep)
                mutableStatus.update { it.copy(complete = true, problem = null) }
                lastSuccess.set(number)
                refreshed.update { it + 1 }
                outdated.trySend(Unit)
                // The server answers again; changes that wait for it need not wait any longer.
                outbox.trySend(Unit)
                if (beginsAnew()) pull(sync)
            } catch (e: ApiException) {
                report(e)
            } catch (_: SQLiteException) {
                mutableStatus.update { it.copy(problem = Problem.STORAGE) }
            } finally {
                mutableStatus.update { it.copy(syncing = false) }
            }
            covered = covers
        }
    }

    /**
     * Has the sync start over when the store has assets from before their server knew collections and it does by now.
     * One that does not is asked again after every sync, as it may be brought up to date any time.
     */
    private suspend fun beginsAnew(): Boolean {
        if (!withContext(Dispatchers.IO) { mirror.lacksTraits() }) return false
        val tells =
            try {
                unlessMissing { api.get<JsonElement>("api/collections", mapOf("scope" to Scope.ALL.key)) } != null
            } catch (e: ApiException) {
                if (e is ApiException.Unreachable) throw e
                // That it cannot say now is no reason to call the sync that worked a failure.
                return false
            }
        withContext(Dispatchers.IO) {
            if (tells) mirror.beginResync()
            if (mirror.keepTellsCollections(tells)) revision.update { it + 1 }
        }
        return tells
    }

    /**
     * Applies page after page. Each is applied with its cursor, so a sync that stops goes on from there. Says whether
     * albums may be counted wrong, since the sync brought something that the list of albums from before it may not know
     * of: then both are to be asked for once more.
     */
    private suspend fun pull(sync: Long): Boolean {
        var hasBrought = false
        while (true) {
            val cursor = withContext(Dispatchers.IO) { mirror.cursor() }
            val page =
                try {
                    api.get<SyncPage>("api/sync", buildMap { cursor?.let { put("after", it) } })
                } catch (e: ApiException.Refused) {
                    // Without a cursor the server has nothing to refuse, so then it is an error like any other.
                    if (e.code != "resync_required" || cursor == null) throw e
                    withContext(Dispatchers.IO) { mirror.beginResync() }
                    continue
                }
            // Most syncs bring nothing, and a large timeline is not read again for that.
            val hasOutrun =
                withContext(Dispatchers.IO) {
                    val changed = mirror.apply(page, sync, readAs)
                    if (changed.removedFaces) pictures.note(Pictured.FACES)
                    if (changed.removedAssets) pictures.note(Pictured.OWN)
                    pictures.dropGone()
                    if (changed.people) peopleRevision.update { it + 1 }
                    if (changed.library) revision.update { it + 1 }
                    changed.isListOutrun
                }
            hasBrought = hasBrought || page.changesEntries
            if (!page.hasMore) return hasOutrun && hasBrought
        }
    }

    /** What the user hides. */
    public val hidden: HiddenArea =
        HiddenArea(api, requests, userId) {
            withContext(Dispatchers.IO) {
                database.look { it.query("SELECT id FROM libraries WHERE kind = 'personal'") { row -> row.getText(0) } }
            }.firstOrNull()
        }

    /** What guests sent to the user's albums. */
    public val guests: Guests = Guests(api, requests, refreshed)

    /**
     * Fetches the list of albums, and what is in those the user changed, before the sync that lets go of the changes on
     * top.
     */
    private suspend fun fetchAlbums(sync: Long) {
        beside {
            val told = api.get<List<ToldAlbum>>("api/albums")
            withContext(Dispatchers.IO) { settle(database.write { keepAlbums(it, told, userId, sync) }) }
        }
        withContext(Dispatchers.IO) { database.look(::albumsWithSentEntries) }.forEach { beside { read(it) } }
    }

    /** Fetches the pins, which one server knows and an older one does not, before the sync lets go of the changes on top. */
    private suspend fun fetchPins(sync: Long) =
        beside {
            val told = unlessMissing { api.get<JsonArray>("api/pins") }
            val isNews = withContext(Dispatchers.IO) { database.write { keepPins(it, told, sync) } }
            if (isNews) revision.update { it + 1 }
        }

    /** Fetches the trips, as [fetchPins] does the pins. */
    private suspend fun fetchTrips(sync: Long) =
        beside {
            val told = unlessMissing { api.get<List<ToldTrip>>("api/trips", mapOf("scope" to Scope.ALL.key)) }
            val isNews = withContext(Dispatchers.IO) { database.write { keepTrips(it, told.orEmpty(), sync) } }
            if (isNews) revision.update { it + 1 }
        }

    /** Has [fetch] get what the sync does not bring. Without an answer that stays as it was; it is no reason not to sync. */
    private suspend fun beside(fetch: suspend () -> Unit) {
        try {
            fetch()
        } catch (e: ApiException) {
            if (e is ApiException.Unreachable || (e is ApiException.Refused && e.code == "unauthenticated")) throw e
        }
    }

    private fun settle(kept: Kept) {
        if (kept.removed) {
            pictures.note(Pictured.SHARED)
            pictures.dropGone()
        }
        if (kept.changed) revision.update { it + 1 }
    }

    /**
     * Keeps what is in the [album] with this id up to date for as long as this is collected, as far as the sync does
     * not bring it, also in which [order] things came into it if it is shown by that. Tells after each time what went
     * wrong, or null.
     */
    public fun reading(
        album: String,
        order: AlbumOrder = AlbumOrder.OLDEST,
    ): Flow<ApiException?> =
        flow {
            openAlbums += album
            try {
                refreshed.collect {
                    val started = TimeSource.Monotonic.markNow()
                    val problem =
                        try {
                            answered {
                                read(album)
                                if (order == AlbumOrder.ADDED) readAdded(album)
                            }
                            null
                        } catch (e: ApiException) {
                            e
                        }
                    emit(problem)
                    // While photos are imported the server tells of changes all the time.
                    delay(maxOf(LEAST_PAUSE, started.elapsedNow() * 4))
                }
            } finally {
                openAlbums -= album
            }
        }

    /** Reads again what changed in albums that were read before and are not open. */
    private suspend fun readOutdated() {
        try {
            withContext(Dispatchers.IO) { database.look { outdatedAlbums(it, System.currentTimeMillis()) } }
                .filterNot(openAlbums::contains)
                .forEach { read(it) }
        } catch (_: ApiException) {
            // They stay outdated, and the next sync asks for them again.
        } catch (_: SQLiteException) {
            mutableStatus.update { it.copy(problem = Problem.STORAGE) }
        }
    }

    /** Reads what is in an [album] from the server unless the sync brings all of it. */
    private suspend fun read(album: String) =
        withContext(Dispatchers.IO) {
            readings.computeIfAbsent(album) { Mutex() }.withLock {
                val reading = database.look { beginReading(it, album, userId) } ?: return@withLock
                val number = changes.beginSync()
                var offset = 0
                while (true) {
                    val page = entriesOf(album, offset) ?: return@withLock
                    settle(database.write { reading.keep(it, page.items) } ?: return@withLock)
                    offset += page.items.size
                    if (!page.hasMore || page.items.isEmpty()) break
                }
                settle(database.write { reading.finish(it, System.currentTimeMillis()) })
                readAs[album] = number
            }
        }

    /** Reads in which order things came into an [album], of which [read] knows what they are. */
    private suspend fun readAdded(album: String) =
        withContext(Dispatchers.IO) {
            if (!database.look { isBeyondSync(it, album) }) return@withContext
            val ids = ArrayList<String>()
            while (true) {
                val page = entriesOf(album, offset = ids.size, AlbumOrder.ADDED) ?: return@withContext
                page.items.mapNotNullTo(ids) { it.asset.picture?.id ?: it.asset.id }
                if (!page.hasMore || page.items.isEmpty()) break
            }
            if (database.write { keepAdded(it, album, ids) }) revision.update { it + 1 }
        }

    /** A page of what is in an [album]; null when it is not there for the user any more, which the store then forgets. */
    private suspend fun entriesOf(
        album: String,
        offset: Int,
        order: AlbumOrder = AlbumOrder.OLDEST,
    ): ToldEntries? =
        try {
            val query =
                buildMap {
                    put("offset", "$offset")
                    put("limit", "$ENTRY_PAGE")
                    if (order != AlbumOrder.OLDEST) put("order", order.text)
                }
            api.get<ToldEntries>("api/albums/$album/assets", query)
        } catch (e: ApiException.Refused) {
            if (e.code != "album_not_found") throw e
            database.write { forgetAlbum(it, album) }
            settle(Kept(changed = true, removed = true))
            null
        }

    private fun report(e: ApiException) {
        mutableStatus.update {
            when {
                e is ApiException.Refused && e.code == "unauthenticated" -> it.copy(signedOut = true)

                e is ApiException.Unreachable -> it.copy(problem = Problem.OFFLINE)

                // Not a problem: the user has as many streams open as the server allows, or somebody else was quicker.
                e is ApiException.Refused && e.code in setOf("too_many_streams", PHOTOS_CHANGED) -> it

                else -> it.copy(problem = Problem.SERVER)
            }
        }
    }

    /** Not in the constructor, where what this needs may not be there yet. */
    private fun start() {
        scope.launch { send() }
        scope.launch { pictures.dropGone() }
        scope.launch { for (wanted in outdated) readOutdated() }
    }

    /** Stops everything. The files stay for the next time the user is signed in. */
    override fun close() {
        scope.cancel()
        media.close()
        database.close()
    }

    public companion object {
        private val LEAST_PAUSE = 200.milliseconds

        /** Between asking for a picture that is being made, longer each time. */
        private val FIRST_PAUSE = 500.milliseconds
        private val LONGEST_PAUSE = 10.seconds

        /** The same while the user watches. */
        private val LONGEST_WAIT = 5.seconds
        private const val MOST_TRIES = 12

        /** A stream that stayed open this long worked, so the next try waits no longer than after the first failure. */
        private val HEALTHY = 60.seconds

        /** How long to wait for queued changes to reach a server that can be reached. */
        private val DELIVERY = 15.seconds

        /**
         * Opens what the phone keeps for the user [userId], in a directory of their own below [files], and below
         * [cache] what Android may delete. No one else who signs in on this phone ever reads or writes there.
         */
        public suspend fun open(
            files: File,
            cache: File,
            userId: String,
            api: ApiClient,
            painter: EditPainter,
        ): Library =
            withContext(Dispatchers.IO) {
                val name = directoryOf(userId)
                val directory = directories(files).resolve(name)
                val database = openDatabase(directory)
                val media = MediaCache(directories(cache).resolve(name))
                Library(userId, database, media, api, painter, directory, shares(cache).resolve(name))
                    .also { it.start() }
            }

        private fun openDatabase(directory: File): Database {
            val file = storeIn(directory)
            return try {
                directory.mkdirs()
                Database(file)
            } catch (e: SQLiteException) {
                if (DAMAGED.none { e.message.orEmpty().startsWith("Error code: $it,") }) throw e
                // Nobody can read it any more, and the server still has all but changes it never got.
                directory.deleteRecursively()
                directory.mkdirs()
                Database(file)
            }
        }

        /** SQLite's codes for a file that is corrupt or not a database. */
        private val DAMAGED = listOf(11, 26)

        /** How many changes the user [userId] made that the server does not have; none in a store nobody can read. */
        internal suspend fun unsent(
            files: File,
            userId: String,
        ): Int =
            withContext(Dispatchers.IO) {
                val file = storeIn(directories(files).resolve(directoryOf(userId)))
                if (!file.exists()) return@withContext 0
                try {
                    Database(file).use { it.look(::countWaiting) }
                } catch (_: SQLiteException) {
                    0
                }
            }

        private fun storeIn(directory: File) = directory.resolve("library.sqlite")

        /** Deletes what the phone keeps for anyone but the user [userId], or for everyone if that is null. */
        internal suspend fun deleteAllBut(
            files: File,
            cache: File,
            userId: String?,
        ) {
            withContext(Dispatchers.IO) {
                val kept = userId?.let(::directoryOf)
                listOf(directories(files), directories(cache), shares(cache))
                    .flatMap { it.listFiles().orEmpty().asList() }
                    .filter { it.name != kept }
                    .forEach(File::deleteRecursively)
            }
        }

        private fun directories(root: File) = root.resolve("libraries")

        private fun shares(cache: File) = cache.resolve("shared")

        /** The id comes from the server and names a directory, so it must be one. */
        private fun directoryOf(userId: String) = UUID.fromString(userId).toString()
    }
}

/** The name of the file in a `Content-Disposition` header; null when the answer is no download. */
private fun attachmentName(header: String?): String? =
    header
        ?.takeIf { it.startsWith("attachment", ignoreCase = true) }
        ?.substringAfter("filename=", "")
        ?.substringBefore(';')
        ?.trim('"', ' ')
        // The server names it after the photo's id, and nothing else may name a file here.
        ?.takeIf { FILE_NAME.matches(it) }

private val FILE_NAME = Regex("[0-9A-Za-z-]+(\\.[0-9A-Za-z]+)?")
