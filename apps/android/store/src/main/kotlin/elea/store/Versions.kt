package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.RetouchSpot
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** The most versions the server keeps of a photo. */
public const val MAX_VERSIONS: Int = 20

/** The most characters of a name, counted as the server does. */
public const val MAX_VERSION_NAME: Int = 80

/** What a photo shows, showed or could show. */
public class PhotoState internal constructor(
    internal val settings: EditSettings,
) {
    /** The state an [EditChange.Set] with the same leads to. */
    public constructor(
        edit: PhotoEdit,
        colour: String,
        masks: List<Mask> = emptyList(),
        spots: List<RetouchSpot> = emptyList(),
    ) : this(EditSettings.of(edit, masks = masks, spots = spots).with(colour))

    public val edit: PhotoEdit get() = settings.edit

    /** As [AssetEdit.colour]. */
    public val colour: String get() = settings.colour
    public val masks: List<Mask> get() = settings.masks
    public val spots: List<RetouchSpot> get() = settings.spots

    /** As [AssetEdit.isKnown]. */
    public val isKnown: Boolean get() = settings.isKnown

    /** Whether it is the file as it is. */
    public val isOriginal: Boolean get() = settings.isNone

    /** All of it in the JSON of the server, with the style among the settings. */
    public val text: String get() = settings.text

    override fun equals(other: Any?): Boolean = other is PhotoState && text == other.text

    override fun hashCode(): Int = text.hashCode()

    public companion object {
        public val ORIGINAL: PhotoState = PhotoState(PhotoEdit.NONE, "{}")
    }
}

/** A state of a photo that is kept under a [name]. */
public data class PhotoVersion(
    val name: String,
    val state: PhotoState,
    /** Whether it is what the photo shows. */
    val isShown: Boolean,
)

/** What a user does to the versions of a photo, which changes nothing of what it shows. */
public sealed class VersionChange {
    /** Keeps a [state] of the photo, null for the one it shows, under a [name] that any other loses. */
    public data class Keep(
        val name: String,
        val state: PhotoState? = null,
    ) : VersionChange()

    public data class Rename(
        val from: String,
        val to: String,
    ) : VersionChange()

    /** Takes the [name] away from the state that has it. */
    public data class Drop(
        val name: String,
    ) : VersionChange()
}

/** The names that go with a saved edit. */
public data class VersionNames(
    val name: String,
    /** For the state before, if that is to be kept and has none; null for nothing to keep. */
    val earlier: String? = null,
)

/** Whether two states, each as [PhotoState.text], are the same to the server. */
internal typealias StateComparison = (String, String) -> Boolean

/** What a queued change does to the names of states, the way the server will. */
@Serializable
internal sealed class Naming {
    @Serializable
    @SerialName("keep")
    data class Keep(
        val name: String,
        val settings: String,
        /** Whether it stands back for a name the state has, for another state with this name and for the most there are. */
        val givesWay: Boolean = false,
    ) : Naming()

    @Serializable
    @SerialName("rename")
    data class Rename(
        val from: String,
        val to: String,
    ) : Naming()

    @Serializable
    @SerialName("drop")
    data class Drop(
        val name: String,
        /** The settings of the only state to take it from; null for whichever has it. */
        val of: String? = null,
    ) : Naming()
}

/** A version in the store, with the settings as [EditSettings.text]. */
@Serializable
internal data class KeptVersion(
    val name: String,
    val settings: String,
)

/** The states of a photo and their names, in the order the server lists them. */
private class NamedStates(
    versions: List<KeptVersion>,
    private val isSame: StateComparison,
) {
    private class Named(
        val settings: EditSettings,
        var name: String?,
    )

    private val states = versions.mapTo(ArrayList()) { Named(EditSettings.of(it.settings), it.name) }

    fun versions(): List<Pair<String, EditSettings>> =
        states.mapNotNull { state -> state.name?.let { it to state.settings } }

    fun nameOf(settings: EditSettings): String? =
        versions().firstOrNull { (_, of) -> of.isStateOf(settings, isSame) }?.first

    fun apply(naming: Naming) {
        when (naming) {
            is Naming.Keep -> {
                keep(naming)
            }

            is Naming.Rename -> {
                if (named(naming.to) == null) named(naming.from)?.name = naming.to
            }

            is Naming.Drop -> {
                val of = naming.of?.let(EditSettings::of)
                named(naming.name)?.takeIf { of == null || it.settings.isStateOf(of, isSame) }?.name = null
            }
        }
    }

    private fun keep(naming: Naming.Keep) {
        val settings = EditSettings.of(naming.settings)
        val same = states.filter { it.settings.isStateOf(settings, isSame) }
        val state =
            same.firstOrNull { it.name != null } ?: same.firstOrNull() ?: Named(settings, null).also(states::add)
        val holder = named(naming.name)
        val isFull = states.count { it.name != null } >= MAX_VERSIONS
        if (naming.givesWay && (state.name != null || holder != null || isFull)) return
        holder?.name = null
        state.name = naming.name
    }

    private fun named(name: String) = states.firstOrNull { it.name == name }
}

private fun readStates(
    connection: SQLiteConnection,
    asset: String,
    isSame: StateComparison,
): NamedStates {
    val kept =
        connection
            .query("SELECT versions FROM assets WHERE id = ?", asset) { it.textOrNull(0) }
            .firstOrNull()
            ?.let { Json.decodeFromString<List<KeptVersion>>(it) }
            .orEmpty()
    val states = NamedStates(kept, isSame)
    connection
        .query("SELECT namings FROM change_versions WHERE asset_id = ? ORDER BY change_id", asset) { it.getText(0) }
        .forEach { Json.decodeFromString<List<Naming>>(it).forEach(states::apply) }
    return states
}

/** The versions of the photo with this [key], with the queued changes. */
internal fun readVersions(
    connection: SQLiteConnection,
    key: Long,
    isSame: StateComparison,
): List<PhotoVersion> {
    val id =
        connection.query("SELECT id FROM assets WHERE key = ? AND is_video = 0", key) { it.getText(0) }.firstOrNull()
            ?: return emptyList()
    val versions = readStates(connection, id, isSame).versions().ifEmpty { return emptyList() }
    val shown = readSettings(connection, id)
    return versions.map { (name, settings) ->
        PhotoVersion(name, PhotoState(settings), isShown = settings.isStateOf(shown, isSame))
    }
}

/** The versions the server sent, as the store keeps them; null for none. */
internal fun versionsOf(row: SyncPage.Asset): String? =
    row.versions
        .map { KeptVersion(it.name, EditSettings.textOf(it.edit, it.style)) }
        .ifEmpty { null }
        ?.let { Json.encodeToString(it) }

/**
 * What saving an edit under [names] does to those of the [asset], which leads from what it shows [before] to [after]. The
 * original is never kept, and what it shows before only when that has no name yet.
 */
internal fun namingsOf(
    connection: SQLiteConnection,
    asset: String,
    names: VersionNames,
    before: EditSettings,
    after: EditSettings,
    isSame: StateComparison,
): List<Naming> {
    if (after.isNone) return emptyList()
    val isUnnamed =
        !before.isNone && !before.isStateOf(after, isSame) &&
            readStates(connection, asset, isSame).nameOf(before) == null
    return listOfNotNull(
        Naming.Keep(names.name, after.text),
        names.earlier?.takeIf { isUnnamed }?.let { Naming.Keep(it, before.text, givesWay = true) },
    )
}

/** What takes [namings] of the photo with this id back, to be asked before they are queued. */
internal fun undoing(
    connection: SQLiteConnection,
    asset: String,
    namings: List<Naming>,
    isSame: StateComparison,
): List<Naming> {
    if (namings.isEmpty()) return emptyList()
    val states = readStates(connection, asset, isSame)
    val before = states.versions()
    namings.forEach(states::apply)
    val after = states.versions()

    fun List<Pair<String, EditSettings>>.has(version: Pair<String, EditSettings>) =
        any { (name, settings) -> name == version.first && settings.isStateOf(version.second, isSame) }
    // All names go first, as one of them may be what another state had.
    return after.filterNot { before.has(it) }.map { (name, settings) -> Naming.Drop(name, settings.text) } +
        before.filterNot { after.has(it) }.map { (name, settings) -> Naming.Keep(name, settings.text, givesWay = true) }
}

/**
 * Makes a [change] to the versions of the photo with this [key] and queues it for the server; says whether it changes
 * anything. Fails with [Impossible] where the server would refuse it.
 */
internal fun enqueue(
    connection: SQLiteConnection,
    change: VersionChange,
    key: Long,
    isSame: StateComparison,
): Boolean {
    val id = photoOf(connection, key) ?: return false
    val states = readStates(connection, id, isSame)
    val names = states.versions().map { (name, _) -> name }
    val (field, naming) =
        when (change) {
            is VersionChange.Keep -> {
                val settings = change.state?.settings ?: readSettings(connection, id)
                if (settings.isNone) throw Impossible(VERSION_NOT_FOUND)
                val own = states.nameOf(settings)
                if (own == change.name) return false
                if (own == null && change.name !in names && names.size >= MAX_VERSIONS) {
                    throw Impossible("too_many_versions")
                }
                Field.VERSION_KEPT to Naming.Keep(change.name, settings.text)
            }

            is VersionChange.Rename -> {
                if (change.from !in names) throw Impossible(VERSION_NOT_FOUND)
                if (change.from == change.to) return false
                if (change.to in names) throw Impossible("version_exists")
                Field.VERSION_RENAMED to Naming.Rename(change.from, change.to)
            }

            is VersionChange.Drop -> {
                if (change.name !in names) return false
                Field.VERSION_DROPPED to Naming.Drop(change.name)
            }
        }
    insert(connection, field, value = true, assetIds = listOf(id), namings = listOf(naming))
    return true
}

/** The names the queued [change] gives and takes. */
internal fun namingsOf(
    connection: SQLiteConnection,
    change: Long,
): List<Naming> =
    connection
        .query("SELECT namings FROM change_versions WHERE change_id = ?", change) { it.getText(0) }
        .flatMap { Json.decodeFromString<List<Naming>>(it) }

/** The names that go with the queued edit, as `setPhotoEdit` takes them; null for none. */
internal fun QueuedChange.namesToKeep(): JsonObject? {
    val kept = namings.filterIsInstance<Naming.Keep>().ifEmpty { return null }
    return buildJsonObject {
        put("name", kept.first().name)
        kept.getOrNull(1)?.let { put("earlier", it.name) }
    }
}

/** The queued change of versions as the command `POST /api/commands` takes. */
internal fun QueuedChange.versionCommand(): JsonObject =
    buildJsonObject {
        val naming = namings.single()
        put(
            "type",
            when (naming) {
                is Naming.Keep -> "keepPhotoVersion"
                is Naming.Rename -> "renamePhotoVersion"
                is Naming.Drop -> "dropPhotoVersion"
            },
        )
        put("assetId", assetIds.single())
        when (naming) {
            is Naming.Keep -> {
                val (settings, style) = EditSettings.of(naming.settings).toSend
                put("name", naming.name)
                put("edit", settings)
                style?.let { put("style", it) }
            }

            is Naming.Rename -> {
                put("from", naming.from)
                put("to", naming.to)
            }

            is Naming.Drop -> {
                put("name", naming.name)
            }
        }
    }

internal const val VERSION_NOT_FOUND = "version_not_found"

/** The server is too old to keep versions. Not a code of the server, which cannot say so. */
internal const val VERSIONS_UNKNOWN = "versions_unknown"
