package elea.android.ui.photos.text

import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** A link in a line of text: which of its [words] it is made of and where it leads. */
internal data class TextLink(
    val words: IntRange,
    val address: String,
)

private val Email = Regex("""[\p{L}\d._%+-]+@[\p{L}\d-]+(?:\.[\p{L}\d-]+)*\.\p{L}{2,}""")

/** A page without `www.` counts by its ending; others are too often two words without the space between them. */
private const val ENDINGS = "de|com|org|net|eu|at|ch|li|lu|fr|it|es|nl|be|dk|pl|cz|uk|info|io|app|dev|shop"
private val Page =
    Regex(
        """(?<![\p{L}\d@._-])(?:https?://[^\s]+|www\.[^\s]+\.[^\s]{2,}|""" +
            """(?:[\p{L}\d](?:[\p{L}\d-]*[\p{L}\d])?\.)+(?:$ENDINGS)(?![\p{L}\d@-]|\.\p{L})(?:/[^\s]*)?)""",
        RegexOption.IGNORE_CASE,
    )
private val Iban =
    Regex("""(?<![\p{L}\d])[A-Z]{2}\d{2}(?: ?[A-Z\d]{4}){2,7}(?: ?[A-Z\d]{1,4})?(?![\p{L}\d])""")

/** International, national as in most of Europe, and North American. */
private val Phone =
    Regex(
        """(?<![\p{L}\d.,:+/-])(?:\+\d|\(?0\d|\(\d{3}\) ?\d{3}-\d{4}(?!\d)|\d{3}-\d{3}-\d{4}(?!\d))""" +
            """(?:[\d()/ –-]*\d)?(?![\p{L}\d]|[.,:]\d)""",
    )
private val PhoneLabel =
    Regex(
        """(?:tel|telefon|telephone|phone|fon|fax|mobil|mobile|handy|ruf|cell|call)\w*[.:]*\s*$""",
        RegexOption.IGNORE_CASE,
    )
private val Date = Regex("""^\d{1,2}[/ –-]\d{1,2}[/ –-](?:\d{2}|\d{4})$""")
private val Scheme = Regex("^https?://", RegexOption.IGNORE_CASE)

/** What ends a sentence or a bracket around an address, not the address. */
private val Trailing = Regex("""[.,;:!?)\]}>'"’“”»«]+$""")

/** The parser is the judge of what was read, as nothing but a page may be opened. */
private fun pageOf(found: String): String? {
    val text = found.replace(Trailing, "")
    return (if (Scheme.containsMatchIn(text)) text else "https://$text").toHttpUrlOrNull()?.toString()
}

/** What to dial for [found], or null when it is some other number, such as that of a receipt. */
private fun numberOf(
    found: String,
    before: String,
): String? {
    val digits = found.replace(Regex("""^(\+.*?)\(0\)"""), "$1").filter { it in '0'..'9' || it == '+' }
    if (digits.count { it != '+' } !in 6..15 || Date.matches(found)) return null
    // A bare row of digits is a number of anything, unless it says that it is dialled.
    val isWritten = found.startsWith('+') || (found.any { it in "()/ –-" } && !found.startsWith("00"))
    return digits.takeIf { isWritten || PhoneLabel.containsMatchIn(before) }
}

/** The pages, e-mail addresses and phone numbers in the [words] of a line, in their order. */
internal fun linksIn(words: List<String>): List<TextLink> {
    val starts = words.runningFold(0) { start, word -> start + word.length + 1 }.dropLast(1)
    val text = words.joinToString("") { "$it " }
    val taken = ArrayList<IntRange>()
    val links = ArrayList<TextLink>()

    fun look(
        pattern: Regex,
        /** Null for what is none, and empty for what no other may be a part of. */
        addressOf: (found: String, before: String) -> String?,
    ) {
        for (match in pattern.findAll(text)) {
            val start = match.range.first
            val end = start + match.value.trimEnd().length
            val range = starts.indexOfLast { it <= start }..starts.indexOfLast { it < end }
            if (taken.any { range.first <= it.last && it.first <= range.last }) continue
            val address = addressOf(match.value, text.substring(0, start)) ?: continue
            taken += range
            if (address.isNotEmpty()) links += TextLink(range, address)
        }
    }
    look(Email) { found, _ -> "mailto:$found" }
    look(Page) { found, _ -> pageOf(found) }
    look(Iban) { _, _ -> "" }
    look(Phone) { found, before -> numberOf(found, before)?.let { "tel:$it" } }
    return links.sortedBy { it.words.first }
}
