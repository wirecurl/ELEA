package elea.core

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull

/**
 * The form in which light and colour and a style are read, as the protocol crate defines it. What a later version added is
 * no matter; what it wrote in another form than this is read by nobody here.
 */
public object LightForm {
    private val number = Form { it.plain?.doubleOrNull != null }
    private val flag = Form { it.plain?.booleanOrNull != null }
    private val byte = Form { it.plain?.intOrNull in 0..UByte.MAX_VALUE.toInt() }
    private val text = Form { it is JsonPrimitive && it.isString }

    private val points =
        Form { points ->
            points is JsonArray &&
                points.all { it is JsonObject && it.keys == setOf("x", "y") && it.values.all(number::fits) }
        }

    private val parts = numbers("hue", "saturation", "luminance")

    private val adjustments =
        Fields(
            listOf(
                "exposure",
                "contrast",
                "highlights",
                "shadows",
                "whites",
                "blacks",
                "evenLight",
                "temperature",
                "tint",
                "vibrance",
                "saturation",
                "texture",
                "clarity",
                "dehaze",
                "noise",
                "colorNoise",
            ).associateWith { number } +
                mapOf(
                    "process" to byte.orNull,
                    "sharpness" to numbers("amount", "radius", "protection"),
                    "vignette" to numbers("amount", "midpoint", "feather", "roundness"),
                    "grain" to numbers("amount", "size", "roughness"),
                    "curves" to Fields(listOf("master", "red", "green", "blue").associateWith { points }),
                    "ranges" to
                        Fields(
                            listOf("red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta")
                                .associateWith { parts },
                        ),
                    "grading" to
                        Fields(
                            listOf("shadows", "midtones", "highlights", "global").associateWith { parts } +
                                listOf("balance", "blending").associateWith { number },
                        ),
                    "look" to
                        Fields(
                            mapOf("name" to text, "strength" to number, "lut" to text.orNull),
                            needed = setOf("name", "strength"),
                        ).orNull,
                ),
        )

    private val style =
        Fields(
            listOf("adjustments", "own", "fitted").associateWith { adjustments } +
                mapOf("name" to text.orNull, "exact" to flag, "strength" to number),
            needed = setOf("strength"),
        )

    /** Whether all of these [adjustments] and this [style] that this app has a name for can be read; null is none. */
    public fun isReadable(
        adjustments: JsonElement?,
        style: JsonElement?,
    ): Boolean =
        (adjustments == null || this.adjustments.fits(adjustments)) && (style == null || this.style.orNull.fits(style))

    private fun numbers(vararg names: String) = Fields(names.associateWith { number })

    private val JsonElement.plain get() = (this as? JsonPrimitive)?.takeUnless { it.isString }

    private val Form.orNull get() = Form { it is JsonNull || fits(it) }

    private fun interface Form {
        fun fits(value: JsonElement): Boolean
    }

    private class Fields(
        private val forms: Map<String, Form>,
        private val needed: Set<String> = emptySet(),
    ) : Form {
        override fun fits(value: JsonElement) =
            value is JsonObject && value.keys.containsAll(needed) &&
                forms.all { (name, form) -> value[name]?.let(form::fits) ?: true }
    }
}
