package elea.store

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** How many photos an album has that nobody opened, whichever of the list, the sync and an answer comes first. */
class AlbumCountsTest {
    @get:Rule
    val folder = TemporaryFolder()

    /** An album with others, by Ben or, if [isOwn], by the user, whose own entries the sync brings then. */
    private inner class Shared(
        val isOwn: Boolean,
    ) : AutoCloseable {
        private val database = Database(folder.newFolder().resolve("library.sqlite"))
        private val changes = Changes(database)
        private val mirror = Mirror(database)

        val count get() = database.look(::readAlbums).single().count

        fun told(
            count: Int,
            asOf: Long?,
            name: String = "Lake",
            members: Int = 1,
        ) = told(9, name, count, if (isOwn) "owner" else "contributor", members = members, asOf = asOf)

        fun list(
            told: String,
            sync: Long = changes.beginSync(),
        ) = database.write { keepAlbums(it, parsedAlbums("[$told]"), ME, sync) }

        fun beginSync() = changes.beginSync()

        /** Everything up to [seq], with [assets], and of the user's own album what is in it now and what no longer. */
        fun sync(
            seq: Long?,
            assets: List<String> = emptyList(),
            added: List<Int> = emptyList(),
            removed: List<Int> = emptyList(),
        ) = mirror.apply(
            parsed(
                page(
                    assets,
                    albumAssets = added.filter { isOwn }.map { entry(9, it) },
                    tombstones = removed.filter { isOwn }.map { goneEntry(9, it) },
                    seq = seq,
                ),
            ),
            changes.beginSync(),
        )

        private fun keys(number: Int) = longArrayOf(key(number))

        private fun key(number: Int) =
            database
                .look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }
                .single()

        fun add(number: Int) = changes.enqueue(listOf(AlbumChange.Add(id(9), keys(number))))

        fun remove(number: Int) = changes.enqueue(listOf(AlbumChange.Remove(id(9), keys(number))))

        fun trash(number: Int) = changes.enqueue(Change.TRASH, keys(number))

        /** The server says it did the next change with the number [seq], or nothing of it as an older one. */
        fun answer(seq: Long?) = changes.sent(checkNotNull(changes.next()).id, seq)

        override fun close() = database.close()

        init {
            mirror.apply(
                parsed(
                    page(
                        listOf(asset(1), asset(2)),
                        listOf(library()),
                        listOf(user()),
                        albums = if (isOwn) listOf(album(9)) else emptyList(),
                    ),
                ),
                changes.beginSync(),
            )
        }
    }

    /** Runs [block] with an album of either kind, in which are five photos of others and photo 1 of the user's. */
    private fun test(block: Shared.() -> Unit) =
        listOf(false, true).forEach { isOwn ->
            Shared(isOwn).use {
                with(it) {
                    list(told(5, asOf = 9))
                    sync(9)
                    add(1)
                    answer(10)
                    list(told(6, asOf = 10))
                    sync(10, added = listOf(1))
                    assertEquals(6, count)
                    block()
                }
            }
        }

    @Test
    fun `a change the list knows of before it is answered counts once`() =
        listOf(false, true).forEach { syncsFirst ->
            test {
                fun change(
                    seq: Long,
                    expected: Int,
                    added: List<Int> = emptyList(),
                    removed: List<Int> = emptyList(),
                ) {
                    added.forEach(::add)
                    removed.forEach(::remove)
                    list(told(expected, asOf = seq))
                    assertEquals("$seq: before the answer", expected, count)
                    if (syncsFirst) sync(seq, added = added, removed = removed)
                    answer(seq)
                    assertEquals("$seq: answered", expected, count)
                    if (!syncsFirst) sync(seq, added = added, removed = removed)
                    assertEquals("$seq: synced", expected, count)
                }
                change(11, 7, added = listOf(2))
                change(12, 6, removed = listOf(1))
                change(13, 5, removed = listOf(2))
            }
        }

    @Test
    fun `taking out the last one leaves nothing whenever it is answered`() =
        Shared(isOwn = false).use {
            with(it) {
                list(told(0, asOf = 10))
                add(1)
                answer(11)
                remove(1)
                list(told(0, asOf = 12))
                sync(12)
                assertEquals(0, count)
                answer(12)
                assertEquals(0, count)
            }
        }

    @Test
    fun `a photo in the trash is not made up for by those of others`() =
        test {
            trash(1)
            assertEquals("queued", 5, count)
            answer(11)
            sync(11, listOf(asset(1, trashedAt = "2026-12-20T10:00:00Z")))
            assertEquals("synced, and the list did not come", 5, count)
            assertFalse(sync(13, listOf(asset(2))).isListOutrun)
            assertEquals("and synced again", 5, count)

            list(told(8, asOf = 12))
            sync(12)
            assertEquals("others added three", 8, count)
        }

    @Test
    fun `a sync that outran the list says so, and the next list counts`() =
        test {
            list(told(7, asOf = 11))
            assertTrue(sync(13, listOf(asset(1, trashedAt = "2026-12-20T10:00:00Z"))).isListOutrun)
            assertFalse("the list was counted once", sync(14).isListOutrun)
            list(told(6, asOf = 14))
            assertFalse(sync(14).isListOutrun)
            assertEquals(6, count)
        }

    @Test
    fun `a list that comes before the sync does not count a photo in the trash off twice`() =
        test {
            trash(1)
            answer(11)
            list(told(5, asOf = 11))
            assertEquals(5, count)
        }

    @Test
    fun `a list from before the one that is kept changes nothing`() =
        test {
            val unchanged = Kept(changed = false, removed = false)
            assertEquals(unchanged, list(told(2, asOf = 9, name = "Sea")))
            assertEquals("nor does it take away what it does not know", unchanged, list(told(8, asOf = 9)))
            assertEquals(6, count)
        }

    @Test
    fun `a change that waited for the network counts on top of the list before it`() =
        test {
            add(2)
            list(told(9, asOf = 12))
            sync(12)
            assertEquals("waiting", 10, count)
            answer(13)
            assertEquals("sent", 10, count)
            sync(13, added = listOf(2))
            assertEquals("synced", 10, count)
            list(told(10, asOf = 13))
            assertEquals("listed", 10, count)
            sync(13)
            assertEquals("both", 10, count)
        }

    @Test
    fun `a list asked for before a change counts if it was told after it`() =
        listOf(11L to 7, 12L to 9).forEach { (asOf, expected) ->
            test {
                val earlier = beginSync()
                add(2)
                answer(12)
                list(told(if (asOf < 12) 8 else 9, asOf), earlier)
                sync(12, added = listOf(2))
                assertEquals("as of $asOf", expected, count)
            }
        }

    @Test
    fun `a command an older server did counts as before there were numbers`() =
        test {
            add(2)
            answer(null)
            assertEquals(7, count)
            list(told(7, asOf = 12))
            assertEquals(7, count)
            sync(12, added = listOf(2))
            assertEquals(7, count)
        }

    @Test
    fun `an older server counts as before there were numbers`() =
        test {
            list(told(8, asOf = null))
            assertEquals(8, count)
            sync(null)
            assertEquals(8, count)
            remove(1)
            assertEquals(7, count)
            answer(null)
            assertEquals(7, count)
            list(told(7, asOf = null))
            assertEquals(7, count)
        }

    @Test
    fun `a server that went back to a backup is listened to again`() =
        test {
            assertFalse(list(told(3, asOf = 4)).changed)
            sync(4)
            list(told(3, asOf = 5))
            sync(5)
            assertEquals(3, count)
        }

    @Test
    fun `an album shared once more counts anew`() =
        Shared(isOwn = true).use {
            with(it) {
                add(1)
                answer(10)
                list(told(6, asOf = 10))
                sync(10, added = listOf(1))
                list(told(1, asOf = 11, members = 0))
                sync(11)
                assertEquals(1, count)
                list(told(3, asOf = 12))
                assertEquals(3, count)
            }
        }

    @Test
    fun `only another count of those of others is news of the sync`() =
        test {
            assertFalse(sync(10).library)
            list(told(8, asOf = 11))
            assertTrue(sync(11).library)
            assertFalse(sync(11).library)
        }

    @Test
    fun `a list from before there were numbers counts on`() {
        val file = folder.root.resolve("library.sqlite")
        Database(file, MIGRATIONS.take(25)).use { old ->
            old.write {
                it.run(
                    """
                    INSERT INTO online_albums (id, name, created_at, role, owner, members, smart, criteria_gone, count,
                        cover_in_library)
                    VALUES (?, 'Lake', 0, 'contributor', 'Ben', 1, 0, 0, 7, 0)
                    """,
                    id(9),
                )
            }
        }
        Database(file).use { assertEquals(7, it.look(::readAlbums).single().count) }
    }
}
