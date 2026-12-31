package elea.engine

/** What light and colour start from. */
public enum class Base {
    /** The picture the camera made. */
    PICTURE,

    /** The light behind it, as its RAW has it. Beyond 25 a temperature does more there than on a picture. */
    LIGHT,
    ;

    internal val isLight get() = this == LIGHT

    internal companion object {
        fun of(isLight: Boolean) = if (isLight) LIGHT else PICTURE
    }
}

/** What a camera made of the light on its sensor in one photo, by which that is drawn in other light. */
public class Sensor private constructor(
    internal val number: Long,
) : AutoCloseable {
    override fun close(): Unit = Native.closeSensor(number)

    public companion object {
        /** Reads a [rendering] in the JSON of the server; null for one that only a later version can read. */
        public fun of(rendering: String): Sensor? = Native.sensor(rendering).takeIf { it != 0L }?.let(::Sensor)
    }
}
