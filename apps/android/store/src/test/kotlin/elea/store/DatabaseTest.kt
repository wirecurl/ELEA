package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteException
import androidx.sqlite.execSQL
import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import elea.media.FileHash
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import kotlin.coroutines.cancellation.CancellationException

class DatabaseTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val file by lazy { folder.root.resolve("library.sqlite") }

    /** As every version so far could; the mirror writes only the latest. */
    private fun SQLiteConnection.insertAsset(
        number: Int,
        library: String,
    ) = run(
        """
        INSERT INTO assets (id, library_id, contributor_id, is_video, taken_at, created_at, display,
            primary_resource_id, favourite, archived, trashed, server_favourite, server_archived, server_trashed,
            generation)
        VALUES (?, ?, ?, 0, 0, 0, 'processed', 'r', 0, 0, 0, 0, 0, 0, 0)
        """,
        id(number),
        library,
        ME,
    )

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
            old.write {
                it.insertAsset(1, PERSONAL)
                it.execSQL("INSERT INTO albums VALUES ('${id(9)}', 'Trip', 0, 0)")
                it.execSQL("INSERT INTO album_assets VALUES ('${id(9)}', '${id(1)}', 0, 0)")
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
    fun `every store that has shipped takes in the photos of the phone next to its own`() {
        for (had in 1..<MIGRATIONS.size) {
            val old = folder.root.resolve("before-phone-$had.sqlite")
            Database(old, MIGRATIONS.take(had)).use { database ->
                database.write {
                    it.insertAsset(1, PERSONAL)
                    it.run(
                        "INSERT INTO resources (id, asset_key, role, sha256, size, camera_raw) VALUES ('r', 1, 'photo', ?, 10, 0)",
                        "%064x".format(1).hexToByteArray(),
                    )
                }
            }
            Database(old).use { database ->
                val media = FakePhone(Clock())
                val file = media.add("a.jpg", "0123456789".toByteArray())
                runBlocking { Phone(database, MutableStateFlow(0L), {}).update(media, setOf(CAMERA_FOLDER)) }
                val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY) }
                assertEquals("from version $had", listOf(true, false), (0..1).map(timeline::isOnlyOnPhone))
                assertEquals(1L, timeline.key(1))

                val hash = FileHash(file, 10, media.modifiedSeconds(file), "%064x".format(1), Long.MAX_VALUE)
                runBlocking { Phone(database, MutableStateFlow(0L), {}).learn(listOf(hash)) }
                assertEquals(1, database.scan { readTimeline(it, TimelineView.LIBRARY) }.size)
            }
        }
    }

    @Test
    fun `a store from before photos could be moved keeps them in their libraries, with what waits`() {
        val libraries = listOf(library(), library(SHARED, "shared"))
        Database(file, MIGRATIONS.take(3)).use { old ->
            old.write {
                it
                    .execSQL(
                        "INSERT INTO libraries VALUES ('$PERSONAL', 'personal', NULL, 0), ('$SHARED', 'shared', 'Home', 0)",
                    )
                it.execSQL("INSERT INTO library_members VALUES ('$PERSONAL', 0, '$ME'), ('$SHARED', 0, '$ME')")
                it.insertAsset(1, PERSONAL)
                it.insertAsset(2, SHARED)
                it.execSQL("INSERT INTO changes (command_id, field, value) VALUES ('c1', 'favourite', 1)")
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
            }
        }

        Database(file).use { database ->
            fun libraries() =
                database.look { it.query("SELECT library_id FROM assets ORDER BY id") { row -> row.getText(0) } }
            assertEquals(listOf(PERSONAL, SHARED), libraries())
            val changes = Changes(database)
            assertEquals("c1", checkNotNull(changes.next()).commandId)

            val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY, Scope.PERSONAL) }
            assertTrue(changes.enqueue(Change.SHARE, longArrayOf(timeline.key(0))))
            assertEquals(listOf(SHARED, SHARED), libraries())
            Mirror(database).apply(parsed(page(libraries = libraries.take(1))), changes.beginSync())
            changes.refused(checkNotNull(changes.next()), "x")
            changes.refused(checkNotNull(changes.next()), "move_forbidden")
            assertEquals("back where the server has it", listOf(PERSONAL, SHARED), libraries())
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
