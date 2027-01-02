package elea.engine

import elea.core.Joining
import elea.core.Mask
import elea.core.MaskKind
import elea.core.Retouch
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** A state a photo was in or is. */
@Serializable
public data class Stage(
    /** How it is turned and cropped: an edit in the JSON of the server. */
    val geometry: String,
    /** As [Colour.text]. */
    val colour: String,
    val masks: List<Mask> = emptyList(),
    val retouch: Retouch = Retouch.NONE,
    /** Whether this app knows all that shows. Otherwise nobody can go back to it here. */
    val isKnown: Boolean,
) {
    internal val text: String get() = FORMAT.encodeToString(this)

    /** Whether the photo shows the same in both, by the same style. */
    public fun isSame(other: Stage): Boolean = Native.isSameStage(text, other.text)

    public companion object {
        /** What each of these [stages] of a photo changed in the one before; the first changed nothing. */
        public fun words(
            stages: List<Stage>,
            width: Int,
            height: Int,
        ): List<Words> = FORMAT.decodeFromString(Native.words(FORMAT.encodeToString(stages), width, height))

        /**
         * The steps to send with an edit, in the JSON of the server: how a photo came to be the one [at] that place of
         * its [stages] since it was opened, the last of them that one.
         */
        public fun steps(
            stages: List<Stage>,
            at: Int,
        ): String = Native.steps(FORMAT.encodeToString(stages), at)
    }
}

/**
 * Whether a photo shows alike and with the same style in two states, however they are written, as the server compares its
 * versions: edits in its JSON, each with its `style` in it.
 */
public fun isSameState(
    one: String,
    other: String,
): Boolean = Native.isSameState(one, other)

/**
 * What only a later app knows of a [state] of a photo, which is as [isSameState] takes it, whatever else is in it: JSON
 * that is the same for two edits as long as nobody changed that. Null for nothing.
 */
public fun unknownOf(state: String): String? = Native.unknownOf(state)

/** What a change did, in the few [phrases] that say most of it. */
@Serializable
public data class Words(
    val phrases: List<Phrase>,
    /** How many more there would be. */
    val more: Int,
)

/** As in `crates/editing`. */
@Serializable
public sealed interface Phrase {
    @Serializable
    @SerialName("nothing")
    public data object Unchanged : Phrase

    /** Something only a later version knows. */
    @Serializable
    @SerialName("unknown")
    public data object Unknown : Phrase

    @Serializable
    @SerialName("reset")
    public data object Reset : Phrase

    @Serializable
    @SerialName("undone")
    public data object Undone : Phrase

    /** The edit came from a duplicate that was merged into the photo. */
    @Serializable
    @SerialName("takenOver")
    public data object TakenOver : Phrase

    /** Light and colour of another photo. */
    @Serializable
    @SerialName("copied")
    public data class Copied(
        val style: StyleWords? = null,
    ) : Phrase

    /** Back to the version saved at that [moment], in seconds since 1970. */
    @Serializable
    @SerialName("back")
    public data class Back(
        val moment: Long,
    ) : Phrase

    @Serializable
    @SerialName("mirrored")
    public data object Mirrored : Phrase

    @Serializable
    @SerialName("turned")
    public data object Turned : Phrase

    @Serializable
    @SerialName("straightened")
    public data class Straightened(
        val degrees: Double,
    ) : Phrase

    @Serializable
    @SerialName("straightenedNot")
    public data object StraightenedNot : Phrase

    /** The perspective it has now, as the photo is seen. */
    @Serializable
    @SerialName("perspective")
    public data class InPerspective(
        val vertical: Double,
        val horizontal: Double,
    ) : Phrase

    @Serializable
    @SerialName("perspectiveNot")
    public data object PerspectiveNot : Phrase

    @Serializable
    @SerialName("cropped")
    public data object Cropped : Phrase

    /** To a ratio, such as 4 to 3, upright 3 to 4. */
    @Serializable
    @SerialName("croppedTo")
    public data class CroppedTo(
        val width: Int,
        val height: Int,
    ) : Phrase

    @Serializable
    @SerialName("croppedNot")
    public data object CroppedNot : Phrase

    @Serializable
    @SerialName("styled")
    public data class Styled(
        val style: StyleWords,
    ) : Phrase

    /** A preset of which no more than its [name] is known. */
    @Serializable
    @SerialName("preset")
    public data class Preset(
        val name: String,
    ) : Phrase

    @Serializable
    @SerialName("styleRemoved")
    public data object StyleRemoved : Phrase

    /** The [value] a setting has now. */
    @Serializable
    @SerialName("amount")
    public data class Amount(
        @SerialName("setting") private val number: Int,
        val value: Double,
    ) : Phrase {
        public val setting: Setting get() = Setting.entries[number]
    }

    @Serializable
    @SerialName("curve")
    public data object Curve : Phrase

    @Serializable
    @SerialName("ranges")
    public data object Ranges : Phrase

    @Serializable
    @SerialName("grading")
    public data object Grading : Phrase

    @Serializable
    @SerialName("maskAdded")
    public data class MaskAdded(
        val mask: MaskName,
    ) : Phrase

    @Serializable
    @SerialName("maskRemoved")
    public data class MaskRemoved(
        val mask: MaskName,
    ) : Phrase

    /** The [value] a setting of the [mask] has now. */
    @Serializable
    @SerialName("maskAmount")
    public data class MaskAmount(
        val mask: MaskName,
        @SerialName("setting") private val number: Int,
        val value: Double,
    ) : Phrase {
        public val setting: Setting get() = Setting.entries[number]
    }

    /** In where it is. */
    @Serializable
    @SerialName("maskChanged")
    public data class MaskChanged(
        val mask: MaskName,
    ) : Phrase

    /** The [mask] has a further [shape] by now. */
    @Serializable
    @SerialName("shapeAdded")
    public data class ShapeAdded(
        val mask: MaskName,
        val joining: Joining,
        val shape: MaskKind,
    ) : Phrase

    @Serializable
    @SerialName("shapeRemoved")
    public data class ShapeRemoved(
        val mask: MaskName,
        val shape: MaskKind,
    ) : Phrase

    /** The [improvement] of what masks of the kind [of] are of has this [strength] now, in percent. */
    @Serializable
    @SerialName("improved")
    public data class Improved(
        val of: MaskKind,
        val improvement: Improvement,
        val strength: Int,
    ) : Phrase

    @Serializable
    @SerialName("improvementRemoved")
    public data class ImprovementRemoved(
        val of: MaskKind,
        val improvement: Improvement,
    ) : Phrase

    @Serializable
    @SerialName("spotsAdded")
    public data class SpotsAdded(
        val count: Int,
    ) : Phrase

    @Serializable
    @SerialName("spotsRemoved")
    public data class SpotsRemoved(
        val count: Int,
    ) : Phrase

    @Serializable
    @SerialName("spotChanged")
    public data object SpotChanged : Phrase

    /** So many red eyes were corrected. */
    @Serializable
    @SerialName("eyesAdded")
    public data class EyesAdded(
        val count: Int,
    ) : Phrase

    @Serializable
    @SerialName("eyesRemoved")
    public data class EyesRemoved(
        val count: Int,
    ) : Phrase

    @Serializable
    @SerialName("eyeChanged")
    public data object EyeChanged : Phrase
}

/** Which style it is and how strong. */
@Serializable
public data class StyleWords(
    /** The name of the preset, if it is one that had one. */
    val preset: String?,
    /** The key of a built-in look or the title of an imported one. */
    val look: String?,
    val isImported: Boolean,
    /** Whether light and colour are only corrected. */
    val isCorrection: Boolean,
    /** In percent. */
    val strength: Double,
    /** Whether it is laid on the photo as it is instead of fitted to it. */
    val isExact: Boolean,
)

/** The edits of a photo that is [width] by [height] pixels as displayed, from its history in the [JSON][json] of the server. */
public class History(
    json: String,
    width: Int,
    height: Int,
) : AutoCloseable {
    private val number = Native.history(json, width, height)

    /** The oldest first. */
    public val versions: List<Version> = FORMAT.decodeFromString(Native.versions(number))

    /** What the photo became with one of the [versions], or with that [step] on the way to it. */
    public fun stage(
        version: Int,
        step: Int? = null,
    ): Stage = FORMAT.decodeFromString(Native.stage(number, version, step ?: -1))

    override fun close(): Unit = Native.closeHistory(number)

    /** A saved edit. */
    @Serializable
    public data class Version(
        val id: Long,
        val words: Words,
        /** As in [Stage]. */
        val isKnown: Boolean,
        /** Null when nobody knows any more. */
        val author: String?,
        /** In seconds since 1970. */
        val createdAt: Long,
        val isUndone: Boolean,
        /** What it was kept as when the server was asked, if it was one of the versions of the photo. */
        val name: String? = null,
        /** What the photo went through before it was saved, the last of them the version; none if that was a single one. */
        val steps: List<Step>,
    )

    @Serializable
    public data class Step(
        val words: Words,
        val isKnown: Boolean,
    )
}
