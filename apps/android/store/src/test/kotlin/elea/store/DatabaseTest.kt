package elea.store

import androidx.sqlite.SQLiteException
import androidx.sqlite.execSQL
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import kotlin.coroutines.cancellation.CancellationException

class DatabaseTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val file by lazy { folder.root.resolve("library.sqlite") }

    private fun numbers(database: Database) =
        database.look { it.query("SELECT n FROM numbers ORDER BY n") { row -> row.getLong(0) } }

    @Test
    fun `a store from any earlier version comes up to date with what it holds`() {
        for (version in 0..MIGRATIONS.size) {
            val old = folder.root.resolve("$version.sqlite")
            Database(old, MIGRATIONS.take(version)).close()
            Database(old).use { database ->
                val state = database.look { it.query("PRAGMA user_version") { row -> row.getLong(0).toInt() } }
                assertEquals(listOf(MIGRATIONS.size), state)
                Mirror(database).apply(parsed(page(assets = listOf(asset(1)))), sync = 1)
            }
        }
    }

    @Test
    fun `runs only the migrations it has not had`() {
        val first = "CREATE TABLE numbers (n INTEGER); INSERT INTO numbers VALUES (1)"
        Database(file, listOf(first)).close()

        Database(file, listOf(first, "INSERT INTO numbers VALUES (2)")).use {
            assertEquals(listOf(1L, 2L), numbers(it))
        }
        Database(file, listOf(first, "INSERT INTO numbers VALUES (2)")).use {
            assertEquals(listOf(1L, 2L), numbers(it))
        }
    }

    @Test
    fun `a migration that fails leaves the store as it was`() {
        val first = "CREATE TABLE numbers (n INTEGER); INSERT INTO numbers VALUES (1)"
        Database(file, listOf(first)).close()

        assertThrows(SQLiteException::class.java) {
            Database(file, listOf(first, "INSERT INTO numbers VALUES (2); INSERT INTO nowhere VALUES (3)"))
        }

        Database(file, listOf(first)).use { assertEquals(listOf(1L), numbers(it)) }
    }

    @Test
    fun `refuses a store that a newer version wrote`() {
        Database(file, listOf("CREATE TABLE numbers (n INTEGER)", "INSERT INTO numbers VALUES (1)")).close()

        assertThrows(IllegalStateException::class.java) { Database(file, listOf("CREATE TABLE numbers (n INTEGER)")) }
    }

    @Test
    fun `a write that fails is rolled back and the next one works`() {
        Database(file, listOf("CREATE TABLE numbers (n INTEGER)")).use { database ->
            assertThrows(IllegalStateException::class.java) {
                database.write<Unit> {
                    it.execSQL("INSERT INTO numbers VALUES (1)")
                    error("stop")
                }
            }
            database.write { it.execSQL("INSERT INTO numbers VALUES (2)") }

            assertEquals(listOf(2L), numbers(database))
        }
    }

    @Test
    fun `whoever comes after it is closed is cancelled`() {
        val database = Database(file)
        database.close()
        assertThrows(CancellationException::class.java) { database.look { } }
    }
}
