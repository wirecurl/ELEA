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
    fun `a store from before albums could be changed keeps its rows and its queue`() {
        Database(file, MIGRATIONS.take(1)).use { old ->
            Mirror(old).apply(
                parsed(page(assets = listOf(asset(1)), albums = listOf(album(9)), albumAssets = listOf(entry(9, 1)))),
                sync = 1,
            )
            old.write {
                it.execSQL("INSERT INTO changes (command_id, field, value) VALUES ('c1', 'favourite', 1)")
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
                it.execSQL("UPDATE assets SET favourite = 1")
            }
        }

        Database(file).use { database ->
            val album = database.look(::readAlbums).single()
            assertEquals(Triple(id(9), "Trip", 1), Triple(album.id, album.name, album.count))
            val changes = Changes(database)
            val waiting = checkNotNull(changes.next())
            assertEquals("c1", waiting.commandId)
            assertEquals(
                """{"type":"setFavourite","favourite":true,"assetIds":["${id(1)}"]}""",
                waiting.command().toString(),
            )

            changes.enqueue(listOf(AlbumChange.Rename(id(9), "Lisbon")))
            changes.sent(waiting.id)
            assertEquals("Lisbon", checkNotNull(changes.next()).name)
        }
    }

    @Test
    fun `every store that has shipped learns to remember searches`() {
        for (had in 1..<MIGRATIONS.size) {
            val old = folder.root.resolve("store-$had.sqlite")
            Database(old, MIGRATIONS.take(had)).close()
            Database(old).use { database ->
                database.write { rememberSearch(it, "dog") }
                assertEquals("from version $had", listOf("dog"), database.look(::readRecentSearches))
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
    fun `a scan reads one moment, whatever is written meanwhile`() {
        Database(file, listOf("CREATE TABLE numbers (n INTEGER)")).use { database ->
            val seen =
                database.scan { connection ->
                    fun count() = connection.query("SELECT count(*) FROM numbers") { it.getLong(0) }.single()
                    val before = count()
                    database.write { it.execSQL("INSERT INTO numbers VALUES (1)") }
                    before to count()
                }
            assertEquals(0L to 0L, seen)
            assertEquals(1, database.scan { it.query("SELECT n FROM numbers") { row -> row.getLong(0) } }.size)
        }
    }

    @Test
    fun `whoever comes after it is closed is cancelled`() {
        val database = Database(file)
        database.close()
        assertThrows(CancellationException::class.java) { database.look { } }
    }
}
