package elea.store

/** How the server draws the map: for a [dark] interface or a light one, with names in [german] or English. */
public data class TileLook(
    val dark: Boolean,
    val german: Boolean,
) {
    private val theme = if (dark) "dark" else "light"
    private val language = if (german) "de" else "en"

    internal val directory: String get() = "$theme-$language"

    /** Twice as many pixels as a tile is long, since the screens of phones are dense. */
    internal val query: Map<String, String> get() = mapOf("theme" to theme, "language" to language, "scale" to "2")
}

/** A square of the map at a zoom level: column [x] and row [y] of 2 to the power of [z] each. */
public data class Tile(
    val z: Int,
    val x: Int,
    val y: Int,
) {
    init {
        require(z in 0..MAX_ZOOM && x in 0 until (1 shl z) && y in 0 until (1 shl z)) { "there is no tile $z/$x/$y" }
    }

    /** The tile as one number, and back with [of]. */
    val key: Long get() = (z.toLong() shl 40) or (x.toLong() shl 20) or y.toLong()

    internal val path: String get() = "$z/$x/$y"

    public companion object {
        /** The highest level the server has tiles for. */
        public const val MAX_ZOOM: Int = 19

        public fun of(key: Long): Tile =
            Tile((key shr 40).toInt(), (key shr 20 and 0xfffff).toInt(), (key and 0xfffff).toInt())
    }
}
