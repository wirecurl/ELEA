package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteException
import androidx.sqlite.SQLiteStatement
import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import androidx.sqlite.execSQL
import java.io.File
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import kotlin.coroutines.cancellation.CancellationException

/**
 * The SQLite file of one account. One connection writes; reading the whole timeline and looking up single assets have
 * one each, so neither waits for a sync or for the other. All calls block.
 */
internal class Database(
    file: File,
    migrations: List<String> = MIGRATIONS,
) : AutoCloseable {
    private val writer = Guarded(file) { migrate(it, migrations) }
    private val timelines = Guarded(file)
    private val lookups = Guarded(file)

    /** Runs [block] in a transaction, which an exception rolls back. */
    fun <T> write(block: (SQLiteConnection) -> T): T = writer.use { it.transaction("IMMEDIATE", block) }

    /** Runs [block], which reads the store as it is at one moment, whatever is written meanwhile. */
    fun <T> scan(block: (SQLiteConnection) -> T): T = timelines.use { it.transaction("DEFERRED", block) }

    fun <T> look(block: (SQLiteConnection) -> T): T = lookups.use(block)

    /** Waits for what runs; whoever comes later is cancelled. */
    override fun close() = listOf(writer, timelines, lookups).forEach { it.close() }

    /** A connection, which only one thread may use at a time. */
    private class Guarded(
        file: File,
        prepare: (SQLiteConnection) -> Unit = {},
    ) {
        private val lock = ReentrantLock()
        private var connection: SQLiteConnection? =
            BundledSQLiteDriver().open(file.path).also {
                try {
                    it.execSQL("PRAGMA busy_timeout = 5000")
                    it.execSQL("PRAGMA journal_mode = WAL")
                    it.execSQL("PRAGMA synchronous = NORMAL")
                    it.execSQL("PRAGMA foreign_keys = ON")
                    prepare(it)
                } catch (e: SQLiteException) {
                    it.close()
                    throw e
                }
            }

        fun <T> use(block: (SQLiteConnection) -> T): T =
            lock.withLock { block(connection ?: throw CancellationException("the library is closed")) }

        fun close() =
            lock.withLock {
                connection?.close()
                connection = null
            }
    }
}

/** Brings the schema up to date; the database keeps the number of the last of [migrations] it had. */
private fun migrate(
    connection: SQLiteConnection,
    migrations: List<String>,
) {
    val version = connection.query("PRAGMA user_version") { it.getLong(0).toInt() }.single()
    check(version <= migrations.size) { "the store was written by a newer version of the app" }
    migrations.drop(version).forEachIndexed { index, migration ->
        connection.transaction("IMMEDIATE") {
            migration.split(";").filter { it.isNotBlank() }.forEach(it::execSQL)
            it.execSQL("PRAGMA user_version = ${version + index + 1}")
        }
    }
}

private inline fun <T> SQLiteConnection.transaction(
    mode: String,
    block: (SQLiteConnection) -> T,
): T {
    execSQL("BEGIN $mode")
    try {
        return block(this).also { execSQL("COMMIT") }
    } catch (e: Throwable) {
        // SQLite has rolled back already after some errors, such as a full disk.
        try {
            execSQL("ROLLBACK")
        } catch (_: Throwable) {
            // The error that made it roll back is the one to report.
        }
        throw e
    }
}

/** Binds [values] in order: text, numbers, bytes, booleans as 0 and 1, and null. */
internal fun SQLiteStatement.bind(vararg values: Any?): SQLiteStatement {
    values.forEachIndexed { index, value ->
        when (value) {
            null -> bindNull(index + 1)
            is String -> bindText(index + 1, value)
            is Long -> bindLong(index + 1, value)
            is Int -> bindLong(index + 1, value.toLong())
            is Boolean -> bindLong(index + 1, if (value) 1 else 0)
            is Double -> bindDouble(index + 1, value)
            is ByteArray -> bindBlob(index + 1, value)
            else -> throw IllegalArgumentException("cannot bind a ${value::class.simpleName}")
        }
    }
    return this
}

internal fun SQLiteConnection.run(
    sql: String,
    vararg values: Any?,
) {
    prepare(sql).use { it.bind(*values).step() }
}

/** Runs a prepared statement once more with other values. */
internal fun SQLiteStatement.again(vararg values: Any?) {
    reset()
    bind(*values).step()
}

internal inline fun <T> SQLiteConnection.query(
    sql: String,
    vararg values: Any?,
    row: (SQLiteStatement) -> T,
): List<T> =
    prepare(sql).use { statement ->
        statement.bind(*values).rows(row)
    }

/** What [row] makes of each row of a statement that is bound. */
internal inline fun <T> SQLiteStatement.rows(row: (SQLiteStatement) -> T): List<T> =
    buildList { while (step()) add(row(this@rows)) }

internal fun SQLiteStatement.textOrNull(column: Int): String? = if (isNull(column)) null else getText(column)

internal fun SQLiteStatement.longOrNull(column: Int): Long? = if (isNull(column)) null else getLong(column)

internal fun SQLiteStatement.intOrNull(column: Int): Int? = longOrNull(column)?.toInt()

internal fun SQLiteStatement.doubleOrNull(column: Int): Double? = if (isNull(column)) null else getDouble(column)
