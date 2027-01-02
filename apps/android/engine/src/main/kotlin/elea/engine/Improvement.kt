package elea.engine

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** What can be made of the sky, the persons or the subject of a photo at a touch, by the keys of `improvements.json`. */
@Serializable
public enum class Improvement {
    @SerialName("bluer")
    BLUER,

    @SerialName("dramatic")
    DRAMATIC,

    @SerialName("evening")
    EVENING,

    @SerialName("brighter")
    BRIGHTER,

    @SerialName("standOut")
    STAND_OUT,

    @SerialName("greyAround")
    GREY_AROUND,
}
