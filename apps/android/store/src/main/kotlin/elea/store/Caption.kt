package elea.store

/** The most characters a caption has, counted as Unicode does. */
public const val MAX_CAPTION: Int = 2000

/** What becomes a caption of what was [typed]: nothing around it, and no control characters but new lines and tabs. */
public fun captionOf(typed: CharSequence): String =
    typed
        .replace(NEW_LINES, "\n")
        .filterNot { it.isISOControl() && it != '\n' && it != '\t' }
        .trim()

private val NEW_LINES = Regex("\\r\\n?")
