package elea.engine

import elea.core.Retouch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** The table of an imported look, which drawing anything with that needs. */
public class LookTable private constructor(
    public val sha256: String,
    internal val number: Long,
) : AutoCloseable {
    override fun close(): Unit = Native.closeLookTable(number)

    public companion object {
        /** Null when these are not the [bytes] of a table. */
        public fun of(
            sha256: String,
            bytes: ByteArray,
        ): LookTable? = Native.lookTable(sha256, bytes).takeIf { it != 0L }?.let { LookTable(sha256, it) }

        /** The SHA-256 of the table that the look in [adjustments] needs; null when it needs none. */
        public fun neededBy(adjustments: String): String? = Native.tableName(adjustments)
    }
}

/** Something that can be laid on a photo: a built-in [look], a preset, which has a [name], or else the correction. */
@Serializable
public data class Offer(
    val id: String,
    /** The key of the look. */
    val look: String? = null,
    val name: String? = null,
    /** The group the preset is listed under, if any. */
    val group: String? = null,
    /** The SHA-256 of the table it needs. */
    val table: String? = null,
    val notes: List<Note> = emptyList(),
) {
    val isCorrection: Boolean get() = look == null && name == null

    /** Something the file of a preset sets that is left out or only close. */
    @Serializable
    public data class Note(
        /** As the server has it. */
        val kind: String,
        /** The name of the profile, or the names of the settings as they are in the file. */
        val detail: String? = null,
    )
}

/** What can be laid on photos, with the presets of a user, which are a list in the [JSON][json] of the server. */
public class Offers(
    json: String,
) : AutoCloseable {
    internal val number = Native.presets(json)
    private val listed by lazy { FORMAT.decodeFromString<Listed>(Native.offers(number)) }

    /** The correction, the built-in looks in their order and the presets. */
    public val all: List<Offer> get() = listed.offers

    /** How many presets are not among them, as only a later app knows all of their settings. */
    public val later: Int get() = listed.later

    /** The id of the one that is the style in [colour]; null for one there is no more, or none. */
    public fun idIn(colour: Colour): String? = Native.laidOffer(number, colour.text)

    override fun close(): Unit = Native.closePresets(number)

    @Serializable
    private class Listed(
        val later: Int,
        val offers: List<Offer>,
    )
}

/** What a photo has of a look, a preset or the correction. */
@Serializable
public data class Style(
    /** The name of the preset, if it is one that had one. */
    val name: String? = null,
    /** The key of the built-in look, or the name of the imported one. */
    val look: String? = null,
    val isCorrection: Boolean,
    /** Whether it is laid on the photo as it is instead of fitted to it. */
    val isExact: Boolean,
    /** In percent. */
    val strength: Double,
    /** Whether that can be changed: not in what a later app laid on in a way only it knows. */
    val isMixable: Boolean,
)

/** A style to lay on other photos, on each in the place of the one it has. */
public class Pattern internal constructor(
    /** In the JSON of the server, as it is on the photo it was chosen on. */
    public val text: String,
    /** Whether it is laid on every photo as it is instead of fitted to it. */
    public val isExact: Boolean,
) {
    /** The SHA-256 of the table it takes to lay it on a photo with this [colour]; null when it takes none. */
    public fun tableFor(colour: Colour): String? = Native.tableForStyle(colour.text, text)
}

/** What an edit shows of a photo: its [geometry] in the JSON of the server, and the [width] and [height] of the file. */
public class Shown(
    internal val geometry: String,
    internal val width: Int,
    internal val height: Int,
)

/** All of an [Offer], made for one photo. */
@JvmInline
public value class Fitting internal constructor(
    internal val text: String,
)

/** Pixels of a whole photo in RGBA with 8 bits each, in sRGB. */
public class Pixels(
    public val width: Int,
    public val height: Int,
    public val bytes: ByteArray,
)

/** A [photo], small, and the [thumbnail] that the server has of its file, by which looks are fitted to it there and here. */
public class Subject(
    photo: Pixels,
    thumbnail: Pixels,
) : AutoCloseable {
    internal val number =
        Native.subject(
            photo.bytes,
            photo.width,
            photo.height,
            thumbnail.bytes,
            thumbnail.width,
            thumbnail.height,
        )

    /**
     * Lets masks be of the subject that the server [found] in the photo and has under this [name]. Without it a stage with
     * such a mask has no [tile]. Says whether it is a map of one.
     */
    public fun learn(
        name: String,
        found: Cells,
    ): Boolean = Native.learnSubject(number, name, found.bytes, found.width, found.height)

    /** The middle of the photo as it was at a [stage], as a square, in its look if it has one that needs a [table]. */
    public fun tile(
        stage: Stage,
        side: Int,
        table: LookTable?,
    ): Pixels = Pixels(side, side, Native.stageTile(number, stage.text, side, table?.number ?: 0))

    override fun close(): Unit = Native.closeSubject(number)
}

/**
 * The [subject] in light and colour of its [own], a [Colour.text] without any style, with [retouch], and turned and cropped as
 * [geometry] says, an edit in the JSON of the server. [width] and [height] are those of the file. Styles are fitted to
 * this, and an exposure in them changes light as [exposing] says.
 */
public class Sitting(
    subject: Subject,
    own: String,
    geometry: String,
    width: Int,
    height: Int,
    private val side: Int,
    exposing: Exposing,
    retouch: Retouch = Retouch.NONE,
) : AutoCloseable {
    private val number =
        Native.sitting(
            subject.number,
            own,
            exposing.text,
            geometry,
            FORMAT.encodeToString(retouch),
            width,
            height,
            side,
        )

    /** Null when there is no offer with this [id] any more, or without the [table] it needs. Takes a while. */
    public fun fitting(
        offers: Offers,
        id: String,
        table: LookTable?,
    ): Fitting? = Native.fitting(number, offers.number, id, table?.number ?: 0)?.let(::Fitting)

    /** The middle of what is shown of the photo, [side] pixels wide and high, with all of a [style] or without one. */
    public fun tile(
        style: Fitting?,
        table: LookTable?,
    ): Pixels = Pixels(side, side, Native.tile(number, style?.text, table?.number ?: 0))

    override fun close(): Unit = Native.closeSitting(number)
}

/** What Rust says that this app does not know is of no use to it. */
internal val FORMAT = Json { ignoreUnknownKeys = true }
