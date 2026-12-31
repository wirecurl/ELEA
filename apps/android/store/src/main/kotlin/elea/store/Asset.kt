package elea.store

import androidx.sqlite.SQLiteConnection
import kotlinx.serialization.Serializable
import java.time.LocalDateTime
import java.time.ZoneOffset

/** Where the time a photo was taken at comes from. */
public enum class CaptureSource(
    internal val text: String,
) {
    OFFSET("offset"),
    GPS("gps"),
    LOCAL("local"),
    CLIENT("client"),
}

/** What a file is to its asset. */
public enum class Role(
    internal val text: String,
) {
    PHOTO("photo"),
    VIDEO("video"),
    AUDIO("audio"),
    ALTERNATE_PHOTO("alternatePhoto"),
    FULL_SIZE_PHOTO("fullSizePhoto"),
    FULL_SIZE_VIDEO("fullSizeVideo"),
    PAIRED_VIDEO("pairedVideo"),
    FULL_SIZE_PAIRED_VIDEO("fullSizePairedVideo"),
    ADJUSTMENT_DATA("adjustmentData"),
    ADJUSTMENT_BASE_PHOTO("adjustmentBasePhoto"),
    ADJUSTMENT_BASE_VIDEO("adjustmentBaseVideo"),
    ADJUSTMENT_BASE_PAIRED_VIDEO("adjustmentBasePairedVideo"),
    PHOTO_PROXY("photoProxy"),
    SIDECAR("sidecar"),
}

/** The nearest place to where a photo was taken. */
public data class Place(
    val city: String,
    val region: String?,
    /** ISO 3166. */
    val countryCode: String,
    /** What it is called in German, null when that is the same. */
    val german: PlaceNames? = null,
)

/** What a place is called in one language. */
@Serializable
public data class PlaceNames(
    val city: String,
    val region: String? = null,
)

/** A city by its name, and by the [german] one when that is another. */
public data class CityName(
    val city: String,
    val german: String? = null,
)

/** A file of an asset. */
public data class Resource(
    val id: String,
    /** Null for one that only a newer app knows. */
    val role: Role?,
    val name: String?,
    val mimeType: String?,
    val size: Long,
    val isRaw: Boolean,
    val width: Int?,
    val height: Int?,
)

/** All there is to tell about one asset. */
public data class Asset(
    val key: Long,
    val isVideo: Boolean,
    /**
     * The wall clock where it was taken, in milliseconds as if it were UTC. Without a [source] nothing says when that
     * was, and this is when it was added.
     */
    val takenAt: Long,
    val offsetSeconds: Int?,
    val source: CaptureSource?,
    val width: Int?,
    val height: Int?,
    val caption: String?,
    val place: Place?,
    val isShared: Boolean,
    val libraryName: String?,
    /** Who added it. */
    val contributor: String?,
    /** Whether that was the user. */
    val isOwn: Boolean,
    /** What the asset shows. */
    val shown: Resource,
    val resources: List<Resource>,
    /** Whether it shows its RAW rather than the photo the camera made of it. */
    val showsRaw: Boolean,
    /** Whether a correction of [takenAt] is on its way to the server. */
    val isTimeQueued: Boolean = false,
    /** Where it was taken by a correction on its way to the server, which names the [place] then; null without one. */
    val queuedLocation: QueuedLocation? = null,
    /** Names the turn and crop of the picture the server shows; null when it is neither turned nor cropped. */
    val geometry: String? = null,
    /** With what is on its way to the server; null when it is to show its file. */
    val edit: AssetEdit? = null,
    /** The states of a photo that are kept under names, in the order the server lists them. Only [Library.asset] has them. */
    val versions: List<PhotoVersion> = emptyList(),
    /** The part of a video that shows, with what is on its way to the server; null for all of it. */
    val trim: AssetTrim? = null,
    /** How long the whole of a video is; null when nobody knows. */
    val wholeMs: Long? = null,
    /** Whether the phone draws it itself, since the server has yet to. */
    val isRedrawn: Boolean = false,
    /** Whether that is without the light and colour of its edit. */
    val lacksLight: Boolean = false,
    /** The file an edit is about, and what is [shown] without one. */
    val file: Resource = shown,
    /**
     * What it was recognised to show, or somebody said it does; null for a video, and from a server that does not
     * recognise anything.
     */
    val contents: Set<PhotoContent>? = null,
    /** Whether the server found a QR code in it, which it may still have to look for. */
    val hasCode: Boolean = false,
    /** Null from a server that knows none. */
    val labels: PhotoLabels? = null,
) {
    /** Whether it has a RAW that the server could read, which it tells by its type. */
    public val hasRaw: Boolean
        get() = resources.any { it.isRaw && it.mimeType != null && it.role in RAW_ROLES }

    /** Whether it can show either: a RAW or what the camera made of it. */
    public val isRawPair: Boolean get() = processed != null && hasRaw

    /** The photo that is there next to a RAW, or instead of one. */
    public val processed: Resource?
        get() = resources.firstOrNull { !it.isRaw && it.role in setOf(Role.PHOTO, Role.FULL_SIZE_PHOTO) }

    /**
     * The file of the photo as it was taken, chosen as the web app does; null when it shows as that. The RAW of a pair is
     * shown as such, and is as the camera took it.
     */
    public val original: Resource?
        get() {
            if (isVideo) return null
            val photos = resources.filter { it.role == Role.PHOTO && it.id != file.id }.sortedBy { it.id }
            val processed = photos.firstOrNull { !it.isRaw }
            val untouched =
                when {
                    file.isRaw -> null

                    file.role == Role.FULL_SIZE_PHOTO -> processed ?: photos.firstOrNull()

                    // One that arrived later is another version of it.
                    else -> processed?.takeIf { it.id < file.id }
                }
            val isEdited = if (isRedrawn) edit != null else shown.id != file.id
            return untouched ?: file.takeIf { isEdited }
        }

    /** The motion of a Live Photo, chosen as the server chooses it: of its edit if it has one, the newest. */
    internal val pairedVideo: Resource?
        get() =
            listOf(Role.FULL_SIZE_PAIRED_VIDEO, Role.PAIRED_VIDEO).firstNotNullOfOrNull { role ->
                resources.filter { it.role == role && !isVideo }.maxByOrNull { it.id }
            }
}

/** What a RAW that shows can be to its asset. */
private val RAW_ROLES = setOf(Role.PHOTO, Role.ALTERNATE_PHOTO)

/** [Asset.hasRaw] of the one with this [id]. */
internal fun readHasRaw(
    connection: SQLiteConnection,
    id: String,
): Boolean =
    connection
        .query(
            """
            SELECT EXISTS (
                SELECT 1 FROM resources r JOIN assets a ON a.key = r.asset_key
                WHERE a.id = ? AND r.camera_raw = 1 AND r.mime_type IS NOT NULL
                    AND r.role IN (${RAW_ROLES.joinToString { "'${it.text}'" }})
            )
            """,
            id,
        ) { it.getLong(0) == 1L }
        .single()

/** What only the server knows of an asset, most of it from the metadata of its file. */
@Serializable
public data class Metadata(
    val camera: Camera? = null,
    val location: Coordinates? = null,
    val faces: List<GuessedFace> = emptyList(),
    val capture: CaptureTime? = null,
    /** What the file says of it; null while that is what it is. */
    val captureCorrection: Corrected<CaptureTime>? = null,
    val locationCorrection: Corrected<Coordinates>? = null,
)

/** What a file says that was corrected; [original] is null when it says nothing. */
@Serializable
public data class Corrected<T>(
    val original: T? = null,
)

/** When something was taken, to the nanosecond. */
@Serializable
public data class CaptureTime(
    @Serializable(LocalTimeText::class) val local: LocalDateTime,
    val offsetSeconds: Int? = null,
) {
    public val moment: Moment get() = Moment(local.toInstant(ZoneOffset.UTC).toEpochMilli(), offsetSeconds)
}

/** What only the server knows of the face with this [id]. */
@Serializable
public data class GuessedFace(
    val id: String,
    /** Who it may be; null when it is known, or nobody comes close. */
    val suggestion: Guess? = null,
    /** Whether a user drew it, who can move it then. */
    val drawn: Boolean = false,
)

/** Somebody with a name, by the [id] of the person. */
@Serializable
public data class Guess(
    val id: String,
    val name: String,
)

@Serializable
public data class Camera(
    val make: String? = null,
    val model: String? = null,
    val lens: String? = null,
)

@Serializable
public data class Coordinates(
    val latitude: Double,
    val longitude: Double,
)

/** What a player can decode, as the server calls it. */
public enum class VideoCodec(
    internal val text: String,
) {
    H264("h264"),
    HEVC("hevc"),
    VP9("vp9"),
    AV1("av1"),
    AAC("aac"),
    MP3("mp3"),
    OPUS("opus"),
}

/** The files of the asset with this [key]. */
internal fun readResources(
    connection: SQLiteConnection,
    key: Long,
): List<Resource> =
    connection.query(
        """
        SELECT id, role, original_filename, mime_type, size, camera_raw, width, height
        FROM resources WHERE asset_key = ? ORDER BY id
        """,
        key,
    ) { row ->
        val role = row.getText(1)
        Resource(
            id = row.getText(0),
            role = Role.entries.firstOrNull { it.text == role },
            name = row.textOrNull(2),
            mimeType = row.textOrNull(3),
            size = row.getLong(4),
            isRaw = row.getLong(5) == 1L,
            width = row.intOrNull(6),
            height = row.intOrNull(7),
        )
    }

internal fun readAsset(
    connection: SQLiteConnection,
    key: Long,
): Asset? {
    val resources = readResources(connection, key)
    return connection
        .query(
            """
            SELECT is_video, taken_at, offset_seconds, capture_source, width, height, $CAPTION, city, region,
                country_code, l.kind = 'shared', l.name, u.name, ${Field.DISPLAY.shown}, primary_resource_id,
                contributor_id IS ($OWNER), assets.id, e.rendering_id, e.geometry_id, place_id, traits,
                (SELECT tells_contents FROM sync_state), rating, keywords, (SELECT tells_labels FROM sync_state),
                whole_ms
            FROM assets LEFT JOIN libraries l ON l.id = library_id LEFT JOIN users u ON u.id = contributor_id
                LEFT JOIN edits e ON e.asset_id = assets.id $WITH_CAPTION
            WHERE key = ? AND trashed <> $AS_HIDDEN
            """,
            key,
        ) { row ->
            val isVideo = row.getLong(0) == 1L
            val source = row.textOrNull(3)
            val city = row.textOrNull(7)
            val country = row.textOrNull(9)
            val showsRaw = row.getLong(13) == 1L
            val id = row.getText(16)
            val rendering = row.textOrNull(17)
            val files = resources.filter { it.id != rendering }
            val edit = readEdit(connection, id)
            val redrawn = readRedrawn(connection, id)
            Asset(
                key = key,
                isVideo = isVideo,
                takenAt = row.getLong(1),
                offsetSeconds = row.intOrNull(2),
                source = CaptureSource.entries.firstOrNull { it.text == source },
                width = row.intOrNull(4),
                height = row.intOrNull(5),
                caption = row.textOrNull(6),
                place =
                    if (city != null && country != null) {
                        Place(city, row.textOrNull(8), country, row.longOrNull(19)?.let { germanNames(connection, it) })
                    } else {
                        null
                    },
                isShared = row.longOrNull(10) == 1L,
                libraryName = row.textOrNull(11),
                contributor = row.textOrNull(12),
                isOwn = row.getLong(15) == 1L,
                shown = shownOf(resources, isVideo, showsRaw, row.getText(14)) ?: return@query null,
                resources = resources,
                showsRaw = showsRaw,
                isTimeQueued = isTimeQueued(connection, id),
                queuedLocation = readQueuedLocation(connection, id),
                geometry = row.textOrNull(18),
                edit = edit,
                trim = if (isVideo) readTrim(connection, id) else null,
                wholeMs = row.longOrNull(25)?.takeIf { isVideo },
                isRedrawn = redrawn != null,
                lacksLight = redrawn?.isOfFile == true && redrawn.light == null && edit?.isAdjusted == true,
                file = shownOf(files, isVideo, showsRaw, row.getText(14)) ?: return@query null,
                contents =
                    row.intOrNull(20)?.takeIf { !isVideo && row.getLong(21) == 1L }?.let(::contentsOf),
                hasCode = row.intOrNull(20)?.let { it and Trait.QR_CODE != 0 } == true,
                labels =
                    if (row.getLong(24) == 1L) PhotoLabels(row.intOrNull(22), keywordsOf(row.getText(23))) else null,
            )
        }.firstOrNull()
}

/** The file an asset shows, chosen as the server chooses it: its RAW, if [raw] is to show, an edit, its original. */
internal fun shownOf(
    resources: List<Resource>,
    isVideo: Boolean,
    raw: Boolean,
    primary: String,
): Resource? {
    val edit = if (isVideo) Role.FULL_SIZE_VIDEO else Role.FULL_SIZE_PHOTO
    val plain = if (isVideo) Role.VIDEO else Role.PHOTO

    fun rank(resource: Resource) =
        when {
            raw && resource.isRaw && (resource.role == Role.PHOTO || resource.role == Role.ALTERNATE_PHOTO) -> 0
            !resource.isRaw && resource.role == edit -> 1
            !resource.isRaw && resource.role == plain -> 2
            resource.id == primary -> 3
            else -> 4
        }
    // Of two alike the newer one, whose id is greater.
    return resources.sortedByDescending { it.id }.minByOrNull(::rank)
}
