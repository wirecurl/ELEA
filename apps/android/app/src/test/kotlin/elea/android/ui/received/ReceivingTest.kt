package elea.android.ui.received

import androidx.lifecycle.ViewModelStore
import elea.backup.ShareTarget
import elea.backup.SharedFile
import elea.backup.Taken
import elea.backup.TargetAlbum
import elea.media.MediaKey
import elea.media.MediaKind
import elea.store.AlbumChange
import elea.store.KnownFile
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class ReceivingTest {
    /** What each file turns out to be; a file is known by its name here, and by its content as its hash. */
    private val files = mutableMapOf<String, Taken>()
    private val known = mutableMapOf<String, KnownFile>()
    private val dropped = mutableListOf<String>()
    private val done = mutableListOf<String>()
    private var gate: CompletableDeferred<Unit>? = null
    private var sends = true
    private var changes = true
    private val refused = mutableSetOf(MediaKey("shared", 1))
    private var target: ShareTarget? = null

    private val intake =
        object : Intake {
            override suspend fun take(file: Handout): Taken {
                gate?.await()
                return files.getValue(checkNotNull(file.name()))
            }

            override fun drop(files: List<SharedFile>) {
                dropped += files.map { it.name }
            }

            override suspend fun known(hashes: List<String>) = known.filterKeys { it in hashes }

            override suspend fun refused() = refused.toSet()

            override suspend fun send(
                files: List<SharedFile>,
                target: ShareTarget,
            ): Boolean {
                gate?.await()
                this@ReceivingTest.target = target
                refused += MediaKey("shared", 2)
                if (sends) done += "send ${files.joinToString { it.name }}"
                return sends
            }

            override suspend fun share(keys: LongArray): Boolean {
                done += "share ${keys.joinToString()}"
                return changes
            }

            override suspend fun change(albums: List<AlbumChange>): Boolean {
                done +=
                    albums.map {
                        when (it) {
                            is AlbumChange.Create -> "create ${it.name}"
                            is AlbumChange.Add -> "add ${it.keys.joinToString()} to ${it.album}"
                            else -> error("not asked for")
                        }
                    }
                return changes
            }
        }

    private fun copied(
        name: String,
        content: String = name,
    ) = Taken.Copied(SharedFile("id-$name", MediaKind.PHOTO, name, 10, content))

    private fun receive(vararg taken: Pair<String, Taken>): Receiving {
        files += taken
        val handed = taken.map { (name, _) -> Handout({ name }) { throw IOException("not read here") } }
        return Receiving(handed, intake, CoroutineScope(Dispatchers.Unconfined))
    }

    private val Receiving.ready get() = state as Receiving.State.Ready

    private fun leave(receiving: Receiving) = ViewModelStore().apply { put("it", receiving) }.clear()

    @Test
    fun `tells apart what is new, what is there and what is no use`() {
        known["b"] = KnownFile(2, isTrashed = false, isShared = true)
        known["c"] = KnownFile(3, isTrashed = true, isShared = false)
        val receiving =
            receive(
                "a" to copied("a"),
                "a again" to copied("a again", content = "a"),
                "b" to copied("b"),
                "c" to copied("c"),
                "d" to Taken.Refused.NOT_MEDIA,
                "e" to Taken.Refused.NOT_MEDIA,
                "f" to Taken.Refused.NO_SPACE,
            )

        val ready = receiving.ready
        assertEquals(listOf("a"), ready.files.map { it.name })
        assertEquals(listOf(2L), ready.known.map { it.key })
        assertEquals(1, ready.trashed)
        assertEquals(mapOf(Taken.Refused.NOT_MEDIA to 2, Taken.Refused.NO_SPACE to 1), ready.refused)
        assertEquals("no copy without a use", setOf("a again", "b", "c"), dropped.toSet())
    }

    @Test
    fun `sends new files along with what is to become of those that are there`() {
        known["b"] = KnownFile(2, isTrashed = false, isShared = false)
        known["c"] = KnownFile(3, isTrashed = false, isShared = true)
        val receiving = receive("a" to copied("a"), "b" to copied("b"), "c" to copied("c"))
        val album = AlbumChange.Create("Sommer")
        receiving.choose(AlbumChange.Create("Winter"), emptyList())
        receiving.choose(album, listOf("old"))

        receiving.send(toShared = true)

        assertEquals(
            listOf("send a", "create Sommer", "add 2, 3 to ${album.album}", "add 2, 3 to old", "share 2"),
            done,
        )
        assertEquals(ShareTarget(true, listOf(TargetAlbum(album.album, "Sommer"), TargetAlbum("old"))), target)
        val sent = receiving.state as Receiving.State.Sent
        assertTrue(sent.uploads && sent.whole)
        assertEquals("not what is refused from here on", setOf(MediaKey("shared", 1)), sent.refusedBefore)
        dropped.clear()
        leave(receiving)
        assertEquals("what is on its way stays", emptyList<String>(), dropped)
    }

    @Test
    fun `files that are there need something to be done with them`() {
        known["b"] = KnownFile(2, isTrashed = false, isShared = false)
        val receiving = receive("b" to copied("b"))
        receiving.send(toShared = false)
        assertEquals("nothing to do", emptyList<String>(), done)
        assertFalse(receiving.ready.canSend(toShared = false, toAlbums = false))
        assertTrue(receiving.ready.canSend(toShared = false, toAlbums = true))

        changes = false
        receiving.send(toShared = true)

        assertEquals(listOf("share 2"), done)
        val sent = receiving.state as Receiving.State.Sent
        assertFalse(sent.uploads)
        assertFalse("the library refused", sent.whole)
    }

    @Test
    fun `nothing useful cannot be sent`() {
        val nothing = receive("a" to Taken.Refused.UNREADABLE).ready
        assertFalse(nothing.canSend(toShared = true, toAlbums = true))
        assertTrue(receive().ready.refused.isEmpty())
    }

    @Test
    fun `what the phone could not keep can be sent once more`() {
        sends = false
        val receiving = receive("a" to copied("a"))
        val ready = receiving.ready
        receiving.choose(AlbumChange.Create("Sommer"), emptyList())

        receiving.send(toShared = false)
        assertTrue(receiving.failed)
        assertSame(ready, receiving.state)
        assertEquals("no album for nothing", emptyList<String>(), done)

        sends = true
        receiving.send(toShared = false)
        assertFalse(receiving.failed)
        assertEquals(listOf("send a", "create Sommer"), done)
    }

    @Test
    fun `leaving before it is sent deletes the copies`() {
        val receiving = receive("a" to copied("a"), "b" to copied("b"))
        leave(receiving)
        assertEquals(listOf("a", "b"), dropped)
    }

    @Test
    fun `what is being sent is sent to its end, once`() {
        val receiving = receive("a" to copied("a"))
        val gate = CompletableDeferred<Unit>().also { gate = it }
        receiving.choose(AlbumChange.Create("Sommer"), emptyList())
        repeat(2) { receiving.send(toShared = false) }
        receiving.again()
        assertSame(Receiving.State.Sending, receiving.state)

        leave(receiving)
        gate.complete(Unit)

        assertEquals(listOf("send a", "create Sommer"), done)
        assertEquals(emptyList<String>(), dropped)
    }

    @Test
    fun `copies anew when Android gives more of the files`() {
        val receiving = receive("a" to copied("a", content = "without its place"))
        files["a"] = copied("a", content = "whole")

        receiving.again()

        assertEquals(listOf("a"), dropped)
        assertEquals(listOf("whole"), receiving.ready.files.map { it.sha256 })
    }

    @Test
    fun `finds the provider behind a user of the phone`() {
        assertEquals("media", providerOf("media"))
        assertEquals("elea.files", providerOf("0@elea.files"))
        assertEquals("elea.files", providerOf("0@10@elea.files"))
        assertEquals("", providerOf(null))
    }
}
