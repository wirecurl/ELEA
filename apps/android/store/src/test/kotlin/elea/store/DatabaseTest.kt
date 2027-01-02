package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteException
import androidx.sqlite.SQLiteStatement
import androidx.sqlite.execSQL
import elea.core.Area
import elea.core.PhotoEdit
import elea.media.CAMERA_FOLDER
import elea.media.Clip
import elea.media.Clock
import elea.media.FakePhone
import elea.media.FileHash
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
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
    fun `a store from before subjects could be masked keeps its looks, its edits and what waits, and draws them`() {
        val table = "ab".repeat(32)
        val look = ""","adjustments":{"look":{"name":"Fjord","lut":"$table","strength":50.0}}"""
        val turned = settings(quarterTurns = 1, more = look)
        // One that a computer made meanwhile.
        val masked = settings(more = masksOf("cd".repeat(32)))
        Database(file, MIGRATIONS.take(28)).use { old ->
            old.write {
                listOf(1, 2, 3).forEach { number -> it.insertAsset(number, PERSONAL) }
                it.run("INSERT INTO presets (list) VALUES ('[]')")
                it.run("INSERT INTO look_tables VALUES (?, ?)", table, byteArrayOf(1, 2))
                it.run("INSERT INTO edits (asset_id, settings, state) VALUES (?, ?, 'pending')", id(1), masked)
                it.run("INSERT INTO edits (asset_id, settings, state) VALUES (?, ?, 'pending')", id(2), turned)
                it.run("INSERT INTO changes (command_id, field, value) VALUES ('c1', 'photo_edit', 1)")
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(3))
                it.run("INSERT INTO change_edits VALUES (?, 1, ?, NULL)", id(3), turned)
                it.run("UPDATE assets SET versions = ? WHERE id = ?", "[${version("a", turned)}]", id(2))
            }
        }
        Database(file).use { database ->
            database.look {
                assertEquals(listOf(MIGRATIONS.size), it.query("PRAGMA user_version") { row -> row.getLong(0).toInt() })
                assertEquals("[]", readPresets(it))
                assertArrayEquals(byteArrayOf(1, 2), readTable(it, table))
                assertEquals(
                    listOf(masked, turned),
                    it.query("SELECT settings FROM edits ORDER BY asset_id") { row -> row.getText(0) },
                )
                val edits = listOf(1, 2, 3).map { number -> checkNotNull(readEdit(it, id(number))) }
                assertEquals(listOf(0, 1, 1), edits.map { edit -> edit.settings.quarterTurns })
                assertEquals("which it knows by now", listOf(true, true, true), edits.map { edit -> edit.isKnown })
                assertEquals(0L, it.query("SELECT count(*) FROM subject_maps") { row -> row.getLong(0) }.single())
            }
            assertEquals(
                "setPhotoEdit",
                checkNotNull(Changes(database).next()).command()["type"]?.jsonPrimitive?.content,
            )
            database.write { keepMap(it, "cd".repeat(32), byteArrayOf(3)) }
            assertArrayEquals(byteArrayOf(3), database.look { readMap(it, "cd".repeat(32)) })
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
    fun `a store from before times could be corrected keeps its rows, its queue and what waits on top`() {
        Database(file, MIGRATIONS.take(8)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.execSQL("UPDATE assets SET taken_at = 5000, capture_source = 'local', trashed = 0, favourite = 1")
                it.execSQL("INSERT INTO changes (command_id, field, value) VALUES ('c1', 'favourite', 1)")
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
            }
        }

        Database(file).use { database ->
            val changes = Changes(database)
            val key = database.look { it.query("SELECT key FROM assets") { row -> row.getLong(0) } }.single()
            changes.enqueue(Correction.ShiftTime(60), longArrayOf(key))
            val asset = database.look { it.query("SELECT taken_at, favourite FROM assets", row = ::pair) }.single()
            assertEquals(65_000L to 1L, asset)
            val waiting = checkNotNull(changes.next())
            assertEquals("c1" to "setFavourite", waiting.commandId to waiting.command()["type"]?.jsonPrimitive?.content)
            changes.sent(waiting.id)
            assertEquals(Correction.ShiftTime(60), checkNotNull(changes.next()).correction)
        }
    }

    private fun pair(row: SQLiteStatement) = row.getLong(0) to row.getLong(1)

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
    fun `a store from before motion photos finds them, on the phone and on the server`() {
        val media = FakePhone(Clock())
        val clip = Clip(700, 300)
        media.add("motion.jpg", clip = clip)
        Database(file, MIGRATIONS.take(5)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.insertAsset(2, PERSONAL)
                it.run(
                    "INSERT INTO resources (id, asset_key, role, sha256, size, camera_raw) VALUES ('r', 1, 'pairedVideo', ?, 10, 0)",
                    "%064x".format(1).hexToByteArray(),
                )
                it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1, generation = 4")
                val volume = media.volumes().single()
                it.run(
                    "INSERT INTO phone_volumes VALUES (?, ?, ?, ?, 1)",
                    volume.name,
                    volume.version,
                    volume.generation,
                    "${media.access} $CAMERA_FOLDER",
                )
                val item = media.items(volume, setOf(CAMERA_FOLDER)).single()
                it.run(
                    """
                    INSERT INTO phone_files (key, volume, media_id, is_video, folder, name, stem, companion, size, modified,
                        generation, taken_at, time_read)
                    VALUES (-1, ?, ?, 0, ?, ?, 'motion', 0, ?, ?, ?, 5, 1)
                    """,
                    item.key.volume,
                    item.key.id,
                    item.folder,
                    item.name,
                    item.size,
                    item.modifiedSeconds,
                    item.generation,
                )
            }
        }

        Database(file).use { database ->
            fun live(): List<Long> {
                val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY) }
                return (0 until timeline.size).filter(timeline::isLive).map(timeline::key).sorted()
            }
            assertEquals("those with a file of their own at once", listOf(1L), live())
            val phone = Phone(database, MutableStateFlow(0L), {})
            runBlocking { phone.update(media, setOf(CAMERA_FOLDER)) }
            assertEquals(listOf(-1L, 1L), live())
            assertEquals(clip, runBlocking { phone.video(-1) }?.clip)

            val mirror = Mirror(database)
            assertNull("reads everything of the server again", mirror.cursor())
            assertTrue("and shows what it has meanwhile", mirror.isComplete())
            mirror.apply(parsed(page(assets = listOf(asset(2, live = true)))), sync = 1)
            assertEquals(listOf(-1L, 2L), live())
        }
    }

    @Test
    fun `a store from before albums of others keeps its albums, its queue and its place in the sync`() {
        Database(file, MIGRATIONS.take(11)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1, generation = 4")
                it.execSQL("INSERT INTO albums VALUES ('${id(9)}', 'Trip', 0, 0)")
                it.execSQL("INSERT INTO album_assets VALUES ('${id(9)}', '${id(1)}', 0, 0)")
                it.execSQL("INSERT INTO changes (command_id, field, value, made_at) VALUES ('c1', 'favourite', 1, 9)")
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
            }
        }

        // The names of places in German have the sync begin again.
        Database(file, MIGRATIONS.take(13)).use { assertEquals("end", Mirror(it).cursor()) }
        Database(file).use { database ->
            assertEquals("c1", Changes(database).next()?.commandId)
            val album = database.look(::readAlbums).single()
            assertEquals(Triple("Trip", 1, null), Triple(album.name, album.count, album.owner))
            assertTrue(album.isRead)
            assertNull(database.scan { readTimeline(it, TimelineView.Album(id(9))) }.entry(0))
        }
    }

    @Test
    fun `a store from before covers were chosen keeps its albums, whose covers the server picks`() {
        Database(file, MIGRATIONS.take(12)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.execSQL("INSERT INTO albums VALUES ('${id(9)}', 'Trip', 0, 0)")
                it.execSQL("INSERT INTO album_assets VALUES ('${id(9)}', '${id(1)}', 0, 0)")
                it.execSQL(
                    """
                    INSERT INTO online_albums (id, name, created_at, role, owner, members, smart, criteria_gone, count,
                        cover_asset_id, cover_in_library)
                    VALUES ('${id(9)}', 'Trip', 0, 'owner', 'Anna', 1, 0, 0, 1, '${id(1)}', 1)
                    """,
                )
            }
        }

        Database(file).use { database ->
            val album = database.look(::readAlbums).single()
            assertEquals(
                Triple(1L, false, AlbumOrder.OLDEST),
                Triple(album.cover?.key, album.isCoverChosen, album.order),
            )
        }
    }

    @Test
    fun `a store from before stacks showed once shows them so, and keeps what waits`() {
        val raw = "INSERT INTO resources (id, asset_key, role, sha256, size, camera_raw) VALUES (?, ?, ?, ?, 10, 1)"
        Database(file, MIGRATIONS.take(6)).use { old ->
            old.write { store ->
                (1..4).forEach { store.insertAsset(it, PERSONAL) }
                store.run(raw, "r1", 1, "alternatePhoto", "%064x".format(1).hexToByteArray())
                store.run(raw, "r2", 2, "adjustmentBasePhoto", "%064x".format(2).hexToByteArray())
                store.execSQL("UPDATE assets SET stack_id = 's', caption = 'Sea', trashed_at = 5 WHERE key <= 3")
                store.execSQL("INSERT INTO stacks VALUES ('s', '$PERSONAL', 'burst', '${id(2)}', 0)")
                store.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1, generation = 4")
                store
                    .execSQL("INSERT INTO changes (command_id, field, value, made_at) VALUES ('c1', 'favourite', 1, 9)")
                store.execSQL("INSERT INTO changes (command_id, field, value, made_at) VALUES ('c2', 'trashed', 1, 9)")
                store.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
                store.run("INSERT INTO change_assets VALUES (?, 2)", id(3))
                store.execSQL("UPDATE assets SET favourite = key = 1, trashed = key = 3")
            }
        }

        Database(file).use { database ->
            val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY) }
            assertEquals(listOf(4L to 1, 2L to 2), (0..1).map { timeline.key(it) to timeline.photos(it) })
            val stack = checkNotNull(database.look { readStack(it, 1, TimelineView.LIBRARY, Scope.ALL, Subject.ANY) })
            assertEquals(listOf(true, false), (0..1).map(stack.photos::isRaw))
            assertEquals(listOf(true, false), (0..1).map(stack.photos::isFavourite))
            assertEquals("Sea", database.look { readAsset(it, 1) }?.caption)

            val mirror = Mirror(database)
            val trash = { checkNotNull(database.scan { readTimeline(it, TimelineView.TRASH) }.expiry(0)) }
            assertNull("the server has not told yet", trash().at)
            assertTrue("which is news", mirror.apply(parsed(page(trashDays = 1, hasMore = true)), sync = 1).library)
            assertEquals(9 + DAY, trash().at)
            assertFalse(mirror.apply(parsed(page(trashDays = 1, hasMore = true)), sync = 1).library)

            val changes = Changes(database)
            val waiting = List(2) { checkNotNull(changes.next()).also { changes.sent(it.id) } }
            assertEquals(listOf("c1", "c2"), waiting.map { it.commandId })
            assertEquals(listOf(listOf(id(1)), listOf(id(3))), waiting.map { it.assetIds })
        }
    }

    @Test
    fun `a store from before people asks for everything again, and loses nothing meanwhile`() {
        Database(file, MIGRATIONS.take(7)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.insertAsset(2, PERSONAL)
                it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1, generation = 4")
                it.execSQL("INSERT INTO albums VALUES ('${id(9)}', 'Trip', 0, 0)")
                it.execSQL("INSERT INTO changes (command_id, field, value, made_at) VALUES ('c1', 'trashed', 1, 9)")
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
                it.execSQL("INSERT INTO changes (command_id, field, value, made_at) VALUES ('c2', 'archived', 1, 9)")
                it.run("INSERT INTO change_assets VALUES (?, 2)", id(2))
                it.execSQL("UPDATE changes SET sent_before_sync = 1 WHERE id = 2")
                it.execSQL("UPDATE assets SET trashed = key = 1, archived = key = 2")
            }
        }

        Database(file).use { database ->
            val mirror = Mirror(database)
            val changes = Changes(database)
            assertNull(mirror.cursor())
            assertTrue("shows what it has meanwhile", mirror.isComplete())
            assertEquals(
                People(emptyList(), complete = false, findsFaces = null),
                database.look { readPeople(it, Scope.ALL) },
            )
            assertEquals("Trip", database.look(::readAlbums).single().name)

            fun trashed() =
                database.look { it.query("SELECT id FROM assets WHERE trashed = 1") { row -> row.getText(0) } }
            assertEquals(listOf(id(1)), trashed())

            val sync = changes.beginSync()
            mirror.apply(parsed(page(assets = listOf(asset(1), asset(2)), cursor = "1", hasMore = true)), sync)
            assertEquals("the queue stays on top", listOf(id(1)), trashed())
            assertFalse(database.look { readPeople(it, Scope.ALL) }.complete)
            mirror.apply(
                parsed(
                    page(
                        people = listOf(person(20, name = "Ada")),
                        faces = listOf(face(30, asset = 2, person = 20)),
                        albums = listOf(album(9)),
                    ),
                ),
                sync,
            )
            val people = database.look { readPeople(it, Scope.ALL) }
            assertTrue(people.complete)
            assertEquals("Ada" to 1, people.all.single().let { it.person.name to it.count })
            assertEquals("c1", checkNotNull(changes.next()).commandId)
            assertEquals(1, changes.waiting())
        }
    }

    @Test
    fun `a store whose first sync broke off before people were known starts it over`() {
        Database(file, MIGRATIONS.take(7)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.execSQL("UPDATE sync_state SET cursor = '1'")
            }
        }
        Database(file).use { database ->
            val mirror = Mirror(database)
            assertNull(mirror.cursor())
            assertFalse(mirror.isComplete())
            mirror.apply(parsed(page(assets = listOf(asset(2)))), sync = 1)
            assertTrue(mirror.isComplete())
            assertEquals(1, database.scan { readTimeline(it, TimelineView.LIBRARY) }.size)
        }
    }

    @Test
    fun `a store from before edits asks for everything again, and keeps the faces and what waits`() {
        Database(file, MIGRATIONS.take(9)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1, generation = 4")
                it.execSQL("UPDATE assets SET generation = 4")
                it.run("INSERT INTO people VALUES (?, ?, 'Ada', 0, NULL, 4)", id(20), PERSONAL)
                it.run(
                    "INSERT INTO faces VALUES (7, ?, ?, NULL, ?, 0.25, 0.125, 0.2, 0.2, 4)",
                    id(30),
                    id(1),
                    id(20),
                )
                it
                    .run(
                        "INSERT INTO changes (command_id, field, value, person_id) VALUES ('c1', 'person_faces', 1, ?)",
                        id(20),
                    )
                it.run("INSERT INTO change_faces VALUES (?, 1, ?)", id(30), id(20))
            }
        }

        Database(file).use { database ->
            val mirror = Mirror(database)
            val changes = Changes(database)
            assertNull(mirror.cursor())
            assertTrue("shows what it has meanwhile", mirror.isComplete())
            val face = database.look { readFaces(it, 1) }.single()
            assertEquals(7L to "Ada", face.face.key to face.person?.name)
            assertEquals(Area(0.25, 0.125, 0.2, 0.2) to false, face.place to face.isDrawnHere)

            val moved = Area(0.5, 0.5, 0.2, 0.2)
            changes.enqueue(FaceChange.Move(7, moved, geometry = null))
            mirror.apply(
                parsed(
                    page(
                        libraries = listOf(library()),
                        assets = listOf(asset(1)),
                        people = listOf(person(20, name = "Ada")),
                        faces = listOf(face(30, asset = 1)),
                    ),
                ),
                changes.beginSync(),
            )
            assertEquals(
                moved to "Ada",
                database.look { readFaces(it, 1) }.single().let { it.place to it.person?.name },
            )
            assertEquals("c1", checkNotNull(changes.next()).commandId)
            assertEquals(2, changes.waiting())

            assertNotNull(changes.enqueue(EditChange.Turn(1), longArrayOf(1)))
            assertTrue(checkNotNull(database.look { readAsset(it, 1) }).isRedrawn)
        }
    }

    @Test
    fun `a store from before German names reads everything again a page at a time, and loses nothing meanwhile`() {
        val media = FakePhone(Clock())
        media.add("a.jpg", "0123456789".toByteArray())
        Database(file, MIGRATIONS.take(13)).use { old ->
            old.write { store ->
                (1..3).forEach { store.insertAsset(it, PERSONAL) }
                store.run(
                    "INSERT INTO resources (id, asset_key, role, sha256, size, camera_raw) VALUES ('r', 1, 'photo', ?, 10, 0)",
                    "%064x".format(1).hexToByteArray(),
                )
                store.execSQL("UPDATE assets SET generation = 4, place_id = 5, city = 'Munich', country_code = 'DE'")
                store.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1, generation = 4")
                store
                    .execSQL("INSERT INTO changes (command_id, field, value, made_at) VALUES ('c1', 'favourite', 1, 9)")
                store.run("INSERT INTO change_assets VALUES (?, 1)", id(2))
                store.execSQL("UPDATE assets SET favourite = key = 2")
            }
            runBlocking { Phone(old, MutableStateFlow(0L), {}).update(media, setOf(CAMERA_FOLDER)) }
            // By hand, as joining them writes columns such a store has not got.
            old.write {
                it.run(
                    "UPDATE phone_files SET sha256 = ?, hashed_at = ?, asset_key = 1",
                    "%064x".format(1).hexToByteArray(),
                    Long.MAX_VALUE,
                )
            }
        }

        fun shown(database: Database) =
            database.scan { readTimeline(it, TimelineView.LIBRARY) }.let { timeline ->
                (0 until timeline.size).associate { timeline.key(it) to timeline.isFavourite(it) }
            }
        val before = mapOf(1L to false, 2L to true, 3L to false)
        val german = PlaceNames("München", "Bayern")
        val pages =
            listOf(
                page(assets = listOf(asset(1, city = "Munich", german = german)), cursor = "1", hasMore = true),
                page(assets = listOf(asset(2, city = "Munich", german = german)), cursor = "2", hasMore = true),
            )
        pages.forEachIndexed { index, page ->
            Database(file).use { database ->
                val mirror = Mirror(database)
                assertEquals("goes on after the last page", "$index".takeIf { index > 0 }, mirror.cursor())
                assertTrue("shows what it has meanwhile", mirror.isComplete())
                assertEquals("the photo of the phone is still the one of the server", before, shown(database))
                mirror.apply(parsed(page), Changes(database).beginSync())
                assertEquals(before, shown(database))
                assertEquals("c1", Changes(database).next()?.commandId)
            }
        }
        Database(file).use { database ->
            // The third one went while the phone was away, which only the last page tells.
            Mirror(database).apply(parsed(page()), Changes(database).beginSync())
            assertEquals(before - 3L, shown(database))
            assertEquals(1, Changes(database).waiting())
            assertEquals(listOf(german), database.scan { readPlaces(it, Scope.ALL) }.map { it.place.german })
        }
    }

    @Test
    fun `a store from before styles reads everything again, if a photo is edited`() {
        fun afterwards(settings: String?): String? {
            file.delete()
            Database(file, MIGRATIONS.take(14)).use { old ->
                old.write {
                    it.insertAsset(1, PERSONAL)
                    settings?.let { edit ->
                        it.run("INSERT INTO edits (asset_id, settings, state) VALUES (?, ?, 'ready')", id(1), edit)
                    }
                    it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1")
                }
            }
            return Database(file, MIGRATIONS.take(15)).use { Mirror(it).cursor() }
        }
        assertEquals("end", afterwards(null))
        assertNull("may have a style of strength 0", afterwards(settings(quarterTurns = 1)))
        assertNull(afterwards(settings(more = ""","adjustments":{"exposure":1.0}""")))
    }

    @Test
    fun `an edit that waits while a store learns of styles stays on show and is sent as it was made`() {
        val lit = settings(more = ""","adjustments":{"exposure":1.0}""")
        val turned = settings(quarterTurns = 1, more = ""","adjustments":{"exposure":1.0}""")
        val style = """{"adjustments":{"exposure":2.0},"strength":50.0}"""
        Database(file, MIGRATIONS.take(14)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.execSQL("UPDATE assets SET width = 300, height = 400")
                it.execSQL(
                    "INSERT INTO resources (id, asset_key, role, sha256, size, camera_raw) VALUES ('r', 1, 'photo', x'01', 10, 0)",
                )
                it.run("INSERT INTO edits (asset_id, settings, state) VALUES (?, ?, 'ready')", id(1), lit)
                it.execSQL("INSERT INTO changes (command_id, field, value) VALUES ('c1', 'photo_edit', 1)")
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
                it.run("INSERT INTO change_edits VALUES (?, 1, ?)", id(1), turned)
                it.run("INSERT INTO redrawn VALUES (?, 400, 300, NULL, 0, ?, 1)", id(1), turned)
                it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1")
            }
        }

        Database(file).use { database ->
            val mirror = Mirror(database)
            val changes = Changes(database)

            fun shown() = checkNotNull(database.look { readAsset(it, 1) })
            assertNull(mirror.cursor())
            assertTrue("shows what it has meanwhile", mirror.isComplete())
            val before = shown()
            assertEquals(PhotoEdit(quarterTurns = 1) to EditState.PENDING, before.edit?.let { it.settings to it.state })
            assertTrue(before.isRedrawn)

            val fromServer = asset(1, size = 400 to 300, edit = edit(rendering = 0x900, settings = lit, style = style))
            mirror.apply(parsed(page(libraries = listOf(library()), assets = listOf(fromServer))), changes.beginSync())
            assertEquals(before.edit to (300 to 400), shown().let { it.edit to (it.width to it.height) })
            assertTrue(shown().isRedrawn)
            val waiting = checkNotNull(changes.next())
            assertEquals("c1", waiting.commandId)
            // Without a style, which has the server keep the one it has.
            assertEquals(
                Json.parseToJsonElement("""{"type":"setPhotoEdit","assetId":"${id(1)}","edit":$turned}"""),
                waiting.command(),
            )
        }
    }

    @Test
    fun `an edit that waits while a store learns of steps is sent without any`() {
        val turned = settings(quarterTurns = 1)
        Database(file, MIGRATIONS.take(16)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it.execSQL("INSERT INTO changes (command_id, field, value) VALUES ('c1', 'photo_edit', 1)")
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
                it.run("INSERT INTO change_edits VALUES (?, 1, ?)", id(1), turned)
                it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1")
            }
        }
        Database(file, MIGRATIONS.take(17)).use { assertEquals("end", Mirror(it).cursor()) }
        Database(file).use { database ->
            val waiting = checkNotNull(Changes(database).next())
            assertEquals("c1" to null, waiting.commandId to waiting.steps)
            assertEquals(
                Json.parseToJsonElement("""{"type":"setPhotoEdit","assetId":"${id(1)}","edit":$turned}"""),
                waiting.command(),
            )
        }
    }

    @Test
    fun `what waits while a store learns to lay looks on many photos is sent as it was made`() {
        val lit = """{"adjustments":{"exposure":1.0}}"""
        Database(file, MIGRATIONS.take(17)).use { old ->
            old.write {
                it.insertAsset(1, PERSONAL)
                it
                    .execSQL(
                        "INSERT INTO changes (command_id, field, value, quarter_turns) VALUES ('c1', 'photo_turn', 1, 3)",
                    )
                it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
                it.run("INSERT INTO change_edits VALUES (?, 1, ?, NULL)", id(1), settings(quarterTurns = 3))
                it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1")
            }
        }
        Database(file, MIGRATIONS.take(18)).use { assertEquals("end", Mirror(it).cursor()) }
        Database(file).use { database ->
            val changes = Changes(database)
            val laid = Restyled(checkNotNull(database.look { readUnstyled(it, 1) }), lit)
            assertTrue((changes.restyle(listOf(laid), lit) as Restyling.Done).undo != null)
            val waiting = checkNotNull(changes.next())
            assertEquals(
                Json.parseToJsonElement("""{"type":"turnPhotos","assetIds":["${id(1)}"],"quarterTurns":3}"""),
                waiting.command(),
            )
            changes.sent(waiting.id)
            assertEquals(Field.PHOTO_STYLE, changes.next()?.field)
        }
    }

    @Test
    fun `a store learns of presets without reading everything again`() {
        Database(file, MIGRATIONS.take(15)).use { old ->
            old.write { it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1") }
        }
        Database(file, MIGRATIONS.take(16)).use {
            assertEquals("end", Mirror(it).cursor())
            assertEquals("[]", it.look(::readPresets))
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
    fun `a store learns of versions with all its photos and changes waiting, from whichever version it comes`() {
        // From the one on whose edits wait with their steps, in the tables they have now.
        for (had in 17..27) {
            val old = folder.root.resolve("versions-$had.sqlite")
            val photos = 300
            Database(old, MIGRATIONS.take(had)).use { store ->
                store.write {
                    repeat(photos) { number -> it.insertAsset(number, PERSONAL) }
                    listOf("favourite", "photo_edit", "photo_undo").forEachIndexed { index, field ->
                        val named = if (field == "photo_undo") "'c1'" else "NULL"
                        it.execSQL(
                            "INSERT INTO changes (command_id, field, value, name) VALUES ('c$index', '$field', 1, $named)",
                        )
                        it.run("INSERT INTO change_assets VALUES (?, ?)", id(index), index + 1)
                    }
                    it.run("INSERT INTO change_edits VALUES (?, 2, ?, NULL)", id(1), settings(quarterTurns = 1))
                    it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1")
                }
            }

            Database(old).use { database ->
                val mirror = Mirror(database)
                val changes = Changes(database)
                assertNull("from $had it reads all again", mirror.cursor())
                assertTrue("and shows what it has meanwhile", mirror.isComplete())
                assertEquals(3, changes.waiting())
                assertEquals(photos, database.look { it.query("SELECT 1 FROM assets") {} }.size)

                val versions =
                    listOf(version("a", settings(quarterTurns = 1)), version("b", settings(quarterTurns = 2)))
                val fromServer = (0 until photos).map { asset(it, versions = if (it == 1) versions else emptyList()) }
                mirror.apply(parsed(page(libraries = listOf(library()), assets = fromServer)), changes.beginSync())
                val key =
                    database.look { it.query("SELECT key FROM assets WHERE id = ?", id(1)) { row -> row.getLong(0) } }
                val told = database.look { readVersions(it, key.single(), WritingPainter::isSame) }
                assertEquals(listOf("a" to true, "b" to false), told.map { it.name to it.isShown })
                assertEquals(
                    listOf("c0", "c1", "c2"),
                    List(3) { checkNotNull(changes.next()).also { changes.sent(it.id) } }.map { it.commandId },
                )
                assertTrue(changes.enqueue(VersionChange.Drop("b"), key.single()))
                assertEquals(1, changes.waiting())
            }
        }
    }

    @Test
    fun `an edit that waits while a store learns what it replaces is not sent over light of a later app`() {
        fun hazy(contrast: Int) = settings(more = ""","adjustments":{"contrast":$contrast,"haze":3}""")
        for ((waiting, isOutdated) in listOf(settings(quarterTurns = 1) to true, hazy(5) to false)) {
            val old = folder.root.resolve("replaces-$isOutdated.sqlite")
            Database(old, MIGRATIONS.take(29)).use { store ->
                store.write {
                    it.insertAsset(1, PERSONAL)
                    it.run("INSERT INTO edits (asset_id, settings, state) VALUES (?, ?, 'ready')", id(1), hazy(1))
                    it.execSQL("INSERT INTO changes (command_id, field, value) VALUES ('c1', 'photo_edit', 1)")
                    it.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
                    it.run("INSERT INTO change_edits VALUES (?, 1, ?, '[]')", id(1), waiting)
                    it.execSQL("UPDATE sync_state SET cursor = 'end', complete = 1")
                }
            }
            Database(old).use { database ->
                assertEquals("it need not read all again", "end", Mirror(database).cursor())
                val changes = Changes(database)
                val next = checkNotNull(changes.next())
                assertEquals(waiting to "[]", next.edit?.text to next.steps)
                assertEquals(isOutdated, changes.isOutdated(next))
            }
        }
    }

    @Test
    fun `a store that was never filled begins with its first sync as before`() {
        Database(file, MIGRATIONS.take(27)).close()
        Database(file).use {
            assertNull(Mirror(it).cursor())
            assertFalse(Mirror(it).isComplete())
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
