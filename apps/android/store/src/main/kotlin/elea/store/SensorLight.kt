package elea.store

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import java.io.File

/** How the server renders the RAW of a photo, which the phone can do as well. */
internal const val RAW_PROCESS = 1

/** The light that the sensor saw, behind the picture the camera made of it. */
public sealed interface SensorLight {
    /** The light as a [picture] whose numbers are no colours, and how the camera's comes from it, as JSON. */
    public class Found(
        public val picture: File,
        public val rendering: String,
    ) : SensorLight

    /** The RAW is there, but no edit can start from it. */
    public data object Refused : SensorLight
}

/** What the server says of the light behind a photo. */
@Serializable
internal class SensorAnswer(
    val state: String,
    val process: Int? = null,
    val rendering: JsonObject? = null,
)
