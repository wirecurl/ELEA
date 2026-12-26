package elea.engine

import kotlinx.serialization.Serializable

/** What the text of a QR code says and where it leads. Whoever made the code chose it, so show it before opening it. */
@Serializable
public data class CodeText(
    /** The page it leads to; null for any other text, which is never to be opened. */
    val address: Address?,
    /** All of it, with what would not show set off. */
    val pieces: List<Piece>,
) {
    /** Where a browser goes, which the code may have written in another way. */
    @Serializable
    public data class Address(
        /** What comes before the [host]. */
        val before: String,
        /** The site it belongs to, with foreign letters in the form that cannot pass for others (`xn--…`). */
        val host: String,
        val after: String,
        /** Whether the [host] has letters of other alphabets. */
        val isForeign: Boolean,
    ) {
        /** Always one of `http` or `https`. */
        val href: String get() = before + host + after
    }

    /** A part of the text, or the number of a character that would not show, such as `U+202E`. */
    @Serializable
    public data class Piece(
        val text: String,
        val isHidden: Boolean,
    )

    public companion object {
        public fun of(code: String): CodeText = FORMAT.decodeFromString(Native.codeText(code))
    }
}
