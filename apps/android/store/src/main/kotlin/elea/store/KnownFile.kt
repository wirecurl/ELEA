package elea.store

import androidx.sqlite.SQLiteConnection

/** An entry of the library that holds a certain file. */
public data class KnownFile(
    val key: Long,
    val isTrashed: Boolean,
    /** Whether it is in the shared library. */
    val isShared: Boolean,
)

/**
 * The entries that hold files with these [hashes], as far as the store knows. Of several, one that is not in the trash,
 * and rather the one in the shared library, which more people see.
 */
internal fun readKnown(
    connection: SQLiteConnection,
    hashes: List<String>,
): Map<String, KnownFile> =
    hashes
        .mapNotNull { hash ->
            connection
                .query(
                    """
                    SELECT a.key, a.trashed, l.kind IS 'shared' AS shared
                    FROM resources r JOIN assets a ON a.key = r.asset_key LEFT JOIN libraries l ON l.id = a.library_id
                    WHERE r.sha256 = ? AND a.trashed <> $AS_HIDDEN ORDER BY a.trashed, shared DESC, a.key LIMIT 1
                    """,
                    hash.hexToByteArray(),
                ) { KnownFile(it.getLong(0), isTrashed = it.getLong(1) != 0L, isShared = it.getLong(2) != 0L) }
                .firstOrNull()
                ?.let { hash to it }
        }.toMap()
