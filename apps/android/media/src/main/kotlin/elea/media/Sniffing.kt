package elea.media

/** How many bytes from its start on tell what a file is. */
public const val HEAD: Int = 16

/**
 * What a file with this [head] is, by the formats the server reads, whatever its name or anyone else says; null when it
 * is neither photo nor video.
 */
public fun mediaKind(head: ByteArray): MediaKind? {
    fun has(
        at: Int,
        text: String,
    ) = head.size >= at + text.length && text.indices.all { head[at + it].toInt() and 0xFF == text[it].code }

    return when {
        // The boxes of ISO files: a brand says what is inside, and a QuickTime movie may begin without one.
        has(4, "ftyp") -> brandKind(String(head, 8, minOf(4, head.size - 8), Charsets.ISO_8859_1))

        MOVIE_BOXES.any { has(4, it) } -> MediaKind.VIDEO

        has(0, "RIFF") -> RIFF_KINDS.entries.firstOrNull { has(8, it.key) }?.value

        VIDEO_HEADS.any { has(0, it) } -> MediaKind.VIDEO

        PHOTO_HEADS.any { has(0, it) } -> MediaKind.PHOTO

        else -> null
    }
}

private fun brandKind(brand: String): MediaKind? =
    when {
        brand in PHOTO_BRANDS -> MediaKind.PHOTO
        brand in AUDIO_BRANDS || brand.length < 4 -> null
        else -> MediaKind.VIDEO
    }

private val PHOTO_BRANDS =
    setOf("heic", "heix", "heim", "heis", "hevc", "hevx", "mif1", "msf1", "avif", "avis", "crx ")
private val AUDIO_BRANDS = setOf("M4A ", "M4B ", "M4P ", "F4A ", "F4B ")
private val MOVIE_BOXES = listOf("moov", "mdat", "wide", "free", "skip", "pnot")
private val RIFF_KINDS = mapOf("WEBP" to MediaKind.PHOTO, "AVI " to MediaKind.VIDEO)
private val VIDEO_HEADS =
    listOf(
        // Matroska and WebM, MPEG program streams and Windows Media.
        "\u001AEß£",
        "\u0000\u0000\u0001º",
        "0&²u\u008EfÏ\u0011",
    )
private val PHOTO_HEADS =
    listOf(
        "ÿØÿ",
        "\u0089PNG\r\n",
        "GIF87a",
        "GIF89a",
        "BM",
        // TIFF, which DNG, CR2, NEF and ARW are too, and the variants of Olympus and Panasonic.
        "II*\u0000",
        "MM\u0000*",
        "IIRO",
        "IIRS",
        "IIU\u0000",
        "FUJIFILMCCD-RAW",
        // JPEG XL, bare and in boxes.
        "ÿ\u000A",
        "\u0000\u0000\u0000\u000CJXL ",
    )
