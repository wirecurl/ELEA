package elea.store

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonObject
import java.time.DateTimeException
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.util.Base64

// What `GET /api/sync` answers. Kinds and roles stay text, so one that a newer server adds does not stop the sync.

@Serializable
internal class SyncPage(
    val users: List<User>,
    val libraries: List<Library>,
    val stacks: List<Stack>,
    val assets: List<Asset>,
    val albums: List<Album>,
    val albumAssets: List<AlbumEntry>,
    /** Both missing from a server that finds no faces yet. */
    val people: List<Person> = emptyList(),
    val faces: List<Face> = emptyList(),
    val tombstones: List<Tombstone>,
    val cursor: String,
    val hasMore: Boolean,
    /** After the last page the sync has brought everything up to this number; missing from an older server. */
    val seq: Long? = null,
    /** For how many days the server keeps what is in the trash. */
    val trashDays: Int,
) {
    /** Whether it has anything but people and faces. */
    val changesLibrary: Boolean
        get() =
            listOf(users, libraries, stacks, assets, albums, albumAssets).any { it.isNotEmpty() } ||
                tombstones.any { it.kind !in OF_PEOPLE }

    /** Whether other assets of the user may be in albums. */
    val changesEntries: Boolean
        get() = assets.isNotEmpty() || albumAssets.isNotEmpty() || tombstones.isNotEmpty()

    val changesPeople: Boolean
        get() = people.isNotEmpty() || faces.isNotEmpty() || tombstones.any { it.kind in OF_PEOPLE }

    /** Whether faces may have disappeared. */
    val removesFaces: Boolean get() = tombstones.any { it.kind in WITH_FACES }

    @Serializable
    class User(
        val id: String,
        val name: String,
    )

    @Serializable
    class Library(
        val id: String,
        val kind: String,
        val name: String? = null,
        val members: List<User>,
    )

    @Serializable
    class Stack(
        val id: String,
        val libraryId: String,
        val kind: String,
        val keyAssetId: String,
    )

    @Serializable
    class Asset(
        val id: String,
        val libraryId: String,
        val contributorId: String,
        val kind: String,
        val capture: Capture? = null,
        @Serializable(InstantText::class) val createdAt: Long,
        val width: Int? = null,
        val height: Int? = null,
        /** Of what the asset shows, which of a trimmed video is a part. */
        val durationMs: Long? = null,
        /** Null from a server that only knows motion in a file of its own. */
        val livePhoto: Boolean? = null,
        val caption: String? = null,
        val display: String,
        @Serializable(Base64Text::class) val thumbhash: ByteArray? = null,
        val stackId: String? = null,
        val primaryResourceId: String,
        val place: Place? = null,
        val favourite: Boolean,
        val archived: Boolean,
        @Serializable(InstantText::class) val trashedAt: Long? = null,
        val trashedBy: String? = null,
        val resources: List<Resource>,
        /** Missing from a server that does not edit yet. */
        val edit: Edit? = null,
        /** Left out when there are none. */
        val versions: List<Version> = emptyList(),
        /** Missing from a server that does not trim yet. */
        val trim: Trim? = null,
        /** Whether the contributor took it with a camera; missing from a server that knows no collections yet. */
        val takenByContributor: Boolean? = null,
        val traits: Traits = Traits(),
        /** When the user last edited it; null when they did not or it shows no edit. */
        @Serializable(InstantText::class) val ownEditAt: Long? = null,
        val rating: Int? = null,
        /** Null from a server that does not know stars either. */
        val keywords: List<String>? = null,
    )

    /** What a photo is besides its kind. */
    @Serializable
    class Traits(
        val selfie: Boolean = false,
        val panorama: Boolean = false,
        val screenshot: Boolean = false,
        /** Null from a server that does not recognise what photos show, which knows nothing of the rest either. */
        val document: Boolean? = null,
        val receipt: Boolean = false,
        val handwriting: Boolean = false,
        val illustration: Boolean = false,
        val qrCode: Boolean = false,
    )

    /** The part a video shows. */
    @Serializable
    class Trim(
        val startMs: Long,
        val endMs: Long,
        val state: String,
        val renderingId: String? = null,
        val downloadDelayMs: Long? = null,
    )

    /** An edit and the picture the asset shows of it, or of the one before; null when it shows its file. */
    @Serializable
    class Edit(
        /** As they are, with what this app does not know. */
        val settings: JsonObject,
        val state: String,
        val rendering: Rendering? = null,
        /** The look, preset or correction in the settings, as it is; null for none. */
        val style: JsonObject? = null,
    )

    /** A state of a photo that is kept under a name, with the settings and the style as in [Edit]. */
    @Serializable
    class Version(
        val name: String,
        val edit: JsonObject,
        val style: JsonObject? = null,
    )

    @Serializable
    class Rendering(
        val id: String,
        /** Stays while only light and colour change; missing when it is neither turned nor cropped. */
        val geometryId: String? = null,
    )

    @Serializable
    class Capture(
        @Serializable(WallClockText::class) val local: Long,
        val offsetSeconds: Int? = null,
        val source: String,
    )

    @Serializable
    class Place(
        val id: Long,
        val city: String,
        val region: String? = null,
        val countryCode: String,
        val latitude: Double,
        val longitude: Double,
        /** Missing when it is called the same in German. */
        val de: PlaceNames? = null,
    )

    @Serializable
    class Resource(
        val id: String,
        val role: String,
        @Serializable(HexText::class) val sha256: ByteArray,
        val size: Long,
        val cameraRaw: Boolean,
        val mimeType: String? = null,
        val originalFilename: String? = null,
        val width: Int? = null,
        val height: Int? = null,
        val durationMs: Long? = null,
    )

    @Serializable
    class Album(
        val id: String,
        val name: String,
        @Serializable(InstantText::class) val createdAt: Long,
    )

    @Serializable
    class AlbumEntry(
        val albumId: String,
        val assetId: String,
        @Serializable(InstantText::class) val addedAt: Long,
    )

    @Serializable
    class Person(
        val id: String,
        val libraryId: String,
        val name: String? = null,
        val hidden: Boolean,
        val coverFaceId: String? = null,
    )

    /** Where a face is, in parts of the width and height of the photo as displayed. */
    @Serializable
    class Face(
        val id: String,
        val assetId: String,
        val personId: String? = null,
        val left: Double,
        val top: Double,
        val width: Double,
        val height: Double,
    )

    /** Something that disappeared; an entry of an album is named by [albumId] and [assetId], anything else by [id]. */
    @Serializable
    class Tombstone(
        val kind: String,
        val id: String? = null,
        val albumId: String? = null,
        val assetId: String? = null,
    )
}

/** The kinds of tombstones that are about nothing but people and faces. */
private val OF_PEOPLE = setOf("person", "face", "libraryFaces")

/** The kinds of tombstones that take faces along. */
private val WITH_FACES = setOf("library", "asset", "face", "libraryFaces")

/** Reads a text the server writes in a form of its own; one that is not in that form makes the answer unreadable. */
internal abstract class ParsedText<T>(
    name: String,
    private val parse: (String) -> T,
    /** How the server wants to read it; null when it is never told. */
    private val write: ((T) -> String)? = null,
) : KSerializer<T> {
    override val descriptor = PrimitiveSerialDescriptor("elea.store.$name", PrimitiveKind.STRING)

    override fun deserialize(decoder: Decoder): T {
        val text = decoder.decodeString()
        return try {
            parse(text)
        } catch (e: IllegalArgumentException) {
            throw SerializationException("not a value of ${descriptor.serialName}: $text", e)
        } catch (e: DateTimeException) {
            throw SerializationException("not a value of ${descriptor.serialName}: $text", e)
        }
    }

    override fun serialize(
        encoder: Encoder,
        value: T,
    ) {
        if (write == null) throw SerializationException("the client only reads these")
        encoder.encodeString(write(value))
    }
}

/** Milliseconds since 1970. */
internal object InstantText : ParsedText<Long>("Instant", { Instant.parse(it).toEpochMilli() })

/** A time without offset, in milliseconds as if it were UTC. */
internal object WallClockText :
    ParsedText<Long>(
        "WallClock",
        { LocalDateTime.parse(it).toInstant(ZoneOffset.UTC).toEpochMilli() },
        {
            Instant
                .ofEpochMilli(it)
                .atOffset(ZoneOffset.UTC)
                .toLocalDateTime()
                .toString()
        },
    )

internal object LocalTimeText : ParsedText<LocalDateTime>("LocalTime", LocalDateTime::parse)

internal object DayText : ParsedText<LocalDate>("Day", LocalDate::parse, LocalDate::toString)

internal object ScopeText :
    ParsedText<Scope>("Scope", { key -> requireNotNull(Scope.entries.firstOrNull { it.key == key }) }, Scope::key)

internal object KindText :
    ParsedText<Kind>("Kind", { key -> requireNotNull(Kind.entries.firstOrNull { it.key == key }) }, Kind::key)

internal object CollectionText :
    ParsedText<PhotoCollection>(
        "PhotoCollection",
        { key -> requireNotNull(PhotoCollection.entries.firstOrNull { it.key == key }) },
        PhotoCollection::key,
    )

internal object Base64Text : ParsedText<ByteArray>("Base64", { Base64.getDecoder().decode(it) })

internal object HexText : ParsedText<ByteArray>("Hex", { it.hexToByteArray() })
