package elea.backup

import elea.media.MediaAccess
import elea.media.MediaIndex
import elea.media.Volume

/** Brings the record up to date with the media store, reading only what changed where that can be told. */
internal class Scanner(
    private val index: MediaIndex,
    private val record: Record,
) {
    /** Returns whether there was anything to take in. */
    @Synchronized
    fun scan(settings: BackupSettings): Boolean {
        val access = index.access()
        val volumes = index.volumes()
        record.mounted(volumes.map { it.name }.toSet())
        val scope = scope(settings, access)
        return volumes.count { scan(it, settings.folders, scope, access) } > 0
    }

    private fun scan(
        volume: Volume,
        folders: Set<String>,
        scope: String,
        access: MediaAccess,
    ): Boolean {
        val known = record.volume(volume.name)
        // Items picked later for an app that sees only a selection keep their old generation.
        val since = known?.generation.takeIf { known?.scope == scope && access.all }
        val generation = volume.generation
        val reset = known != null && known.version != volume.version
        if (!reset && since != null && since == generation) return false
        when {
            reset -> {
                record.replace(volume, scope, index.items(volume, folders))
            }

            // The ids are read after the items: one that is in neither comes with the next generation.
            since == null || generation == null || since > generation -> {
                val items = index.items(volume, folders)
                record.update(volume, scope, items, items.map { it.key.id }.toSet())
            }

            else -> {
                record.update(volume, scope, index.items(volume, folders, since), index.ids(volume, folders))
            }
        }
        return true
    }

    private fun scope(
        settings: BackupSettings,
        access: MediaAccess,
    ) = "${access.photos}/${access.videos} ${settings.folders.sorted().joinToString("|")}"
}
