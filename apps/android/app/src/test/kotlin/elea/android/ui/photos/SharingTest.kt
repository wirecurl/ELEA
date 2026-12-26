package elea.android.ui.photos

import elea.core.ApiException
import elea.media.MediaKey
import elea.media.MediaKind
import elea.store.Asset
import elea.store.NoRoom
import elea.store.PhoneFile
import elea.store.Resource
import elea.store.SavedFile
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import kotlin.time.Duration.Companion.days
import kotlin.time.Duration.Companion.seconds

class SharingTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val phone = mutableMapOf<Long, PhoneFile>()
    private val server = mutableMapOf<Long, Asset>()

    /** What albums of others show, and what saves it. */
    private val shared = mutableMapOf<Long, (File) -> SavedFile?>()

    private var save: suspend (Asset, File, (Long) -> Unit) -> Boolean = { asset, target, onBytes ->
        target.writeText("original ${asset.key}")
        onBytes(asset.shown.size)
        true
    }
    private val originals =
        object : Originals {
            override suspend fun onPhone(key: Long) = phone[key]

            override suspend fun onServer(key: Long) = server[key]

            override suspend fun save(
                asset: Asset,
                target: File,
                onBytes: (Long) -> Unit,
            ) = this@SharingTest.save(asset, target, onBytes)

            override suspend fun isInAlbum(key: Long) = key in shared

            override suspend fun saveShared(
                key: Long,
                directory: File,
                onBytes: (Long) -> Unit,
            ) = shared.getValue(key)(directory).also { onBytes(70) }
        }

    private fun test(block: suspend (Sharing) -> Unit) =
        runBlocking {
            val sharing = Sharing(this, originals, folder.root)
            // The cleanup it starts with, which would otherwise run into what the test puts into the folder.
            coroutineContext.job.children.forEach { it.join() }
            withTimeout(10.seconds) { block(sharing) }
        }

    private suspend inline fun <reified T : Sharing.State> Sharing.reach(): T {
        while (true) {
            (state as? T)?.let { return it }
            yield()
        }
    }

    private fun file(name: String) =
        PhoneFile(
            MediaKey("external_primary", name.hashCode().toLong()),
            MediaKind.PHOTO,
            "image/jpeg",
            "DCIM/Camera/",
            name,
            size = 10,
            modifiedSeconds = 1,
            takenAt = 0,
            width = null,
            height = null,
            durationMs = null,
        )

    private fun asset(
        key: Long,
        name: String?,
        size: Long = 100,
        isVideo: Boolean = false,
    ): Asset {
        val shown =
            Resource(
                "r$key",
                null,
                name,
                if (isVideo) null else "image/heic",
                size,
                isRaw = false,
                width = null,
                height = null,
            )
        return Asset(
            key,
            isVideo,
            takenAt = 0,
            offsetSeconds = null,
            source = null,
            width = null,
            height = null,
            caption = null,
            place = null,
            isShared = false,
            libraryName = null,
            contributor = null,
            isOwn = true,
            shown,
            listOf(shown),
            showsRaw = false,
        )
    }

    @Test
    fun `the phone's own files are ready at once, the others once they are saved, in order`() =
        test { sharing ->
            server[1] = asset(1, "IMG_1.HEIC")
            phone[-2] = file("PXL_2.jpg")
            server[3] = asset(3, "IMG_1.HEIC", isVideo = true)

            sharing.start(listOf(1, -2, 3))

            val (first, second, third) = sharing.reach<Sharing.State.Ready>().files
            assertEquals(Handed.Own(file("PXL_2.jpg")), second)
            first as Handed.Saved
            third as Handed.Saved
            assertEquals("original 1", first.file.readText())
            assertEquals("the same name does not write over it", "original 3", third.file.readText())
            assertEquals(listOf("IMG_1.HEIC", "IMG_1.HEIC"), listOf(first.file.name, third.file.name))
            assertEquals(listOf("image/heic", "video/*"), listOf(first.mimeType, third.mimeType))
        }

    @Test
    fun `tells how far the originals are, and gives up on them`() =
        test { sharing ->
            server[1] = asset(1, "a.jpg", size = 100)
            server[2] = asset(2, "b.jpg", size = 300)
            val late = CompletableDeferred<(Long) -> Unit>()
            save = { asset, target, onBytes ->
                target.writeText("part")
                onBytes(if (asset.key == 2L) 50 else asset.shown.size)
                if (asset.key == 2L) {
                    late.complete(onBytes)
                    CompletableDeferred<Unit>().await()
                }
                true
            }
            sharing.start(listOf(1, 2))
            val tell = late.await()

            val state = sharing.reach<Sharing.State.Fetching>()
            assertEquals(2 to 2, state.item to state.items)
            assertEquals(150L to 400L, state.bytes to state.total)
            sharing.dismiss()
            tell(200)
            assertNull("the thread that writes may be late", sharing.state)
            while (folder.root
                    .listFiles()
                    .orEmpty()
                    .isNotEmpty()
            ) {
                yield()
            }
        }

    @Test
    fun `says what went wrong, leaves nothing behind and can try again`() =
        test { sharing ->
            server[1] = asset(1, "a.jpg")
            val works = save
            val failures =
                mapOf(
                    ApiException.Unreachable(IOException()) to Sharing.Problem.OFFLINE,
                    ApiException.Unexpected(200) to Sharing.Problem.SERVER,
                    NoRoom(IOException()) to Sharing.Problem.STORAGE,
                )
            for ((failure, problem) in failures) {
                save = { _, target, _ ->
                    target.writeText("part")
                    throw failure
                }
                sharing.start(listOf(1))
                assertEquals(problem, sharing.reach<Sharing.State.Failed>().problem)
                assertTrue(
                    folder.root
                        .listFiles()
                        .orEmpty()
                        .isEmpty(),
                )
            }
            save = works
            sharing.retry()
            assertEquals(1, sharing.reach<Sharing.State.Ready>().files.size)
        }

    @Test
    fun `a photo whose edit the server has yet to draw is not shared as it was before`() =
        test { sharing ->
            var saved = 0
            save = { _, _, _ ->
                saved += 1
                true
            }
            server[1] = asset(1, "a.jpg")
            server[2] = asset(2, "b.jpg").copy(isRedrawn = true)
            sharing.start(listOf(1, 2))
            assertEquals(Sharing.Problem.NOT_DRAWN, sharing.reach<Sharing.State.Failed>().problem)
            assertEquals(0, saved)

            server[2] = asset(2, "b.jpg")
            sharing.retry()
            assertEquals(2, sharing.reach<Sharing.State.Ready>().files.size)
        }

    @Test
    fun `shares all or nothing`() =
        test { sharing ->
            phone[-1] = file("a.jpg")
            sharing.start(listOf(-1, 5))
            assertEquals(
                "not on the phone any more",
                Sharing.Problem.GONE,
                sharing.reach<Sharing.State.Failed>().problem,
            )

            server[5] = asset(5, "b.jpg")
            save = { _, _, _ -> false }
            sharing.start(listOf(-1, 5))
            assertNull(sharing.state)
            assertEquals("nor on the server", Sharing.Problem.GONE, sharing.reach<Sharing.State.Failed>().problem)

            sharing.start(List(Sharing.MOST + 1) { -1 })
            assertEquals(Sharing.Problem.TOO_MANY, sharing.reach<Sharing.State.Failed>().problem)
        }

    @Test
    fun `what an album of others shows comes as the server names it, of a size nobody knows before`() =
        test { sharing ->
            server[1] = asset(1, "a.jpg", size = 100)
            shared[7] = { SavedFile(it.resolve("7.heic").apply { writeText("shared") }, "image/heic") }
            shared[8] = { SavedFile(it.resolve("8").apply { writeText("shared too") }, null) }
            val states = mutableListOf<Sharing.State.Fetching>()
            val saves = save
            save = { asset, target, onBytes ->
                states += sharing.state as Sharing.State.Fetching
                saves(asset, target, onBytes)
            }

            sharing.start(listOf(7, 1, 8))

            val files = sharing.reach<Sharing.State.Ready>().files.map { it as Handed.Saved }
            assertEquals(listOf("shared", "original 1", "shared too"), files.map { it.file.readText() })
            assertEquals(listOf("image/heic", "image/heic", "*/*"), files.map { it.mimeType })
            val fetching = states.single()
            assertNull("how much there is in all", fetching.total)
            assertEquals(
                listOf(3L, 3L, 240L),
                listOf(fetching.item, fetching.items, fetching.bytes).map(Number::toLong),
            )
        }

    @Test
    fun `says when an album allows no downloads any more, or shows a photo no longer`() =
        test { sharing ->
            shared[7] = { throw ApiException.Refused(403, "downloads_not_allowed", emptyList(), null, "no") }
            sharing.start(listOf(7))
            assertEquals(Sharing.Problem.NOT_ALLOWED, sharing.reach<Sharing.State.Failed>().problem)

            shared[7] = { null }
            sharing.retry()
            assertEquals(Sharing.Problem.GONE, sharing.reach<Sharing.State.Failed>().problem)
        }

    @Test
    fun `lets go of files after a day`() =
        test { sharing ->
            val old = folder.newFolder("old").apply { resolve("a.jpg").writeText("a") }
            old.setLastModified(System.currentTimeMillis() - 2.days.inWholeMilliseconds)
            val recent = folder.newFolder("recent")
            phone[-1] = file("a.jpg")
            sharing.start(listOf(-1))
            sharing.reach<Sharing.State.Ready>()
            assertFalse(old.exists())
            assertTrue(recent.exists())
        }

    @Test
    fun `lets go of old files even if nothing is shared again`() {
        val old = folder.newFolder("old")
        old.setLastModified(System.currentTimeMillis() - 2.days.inWholeMilliseconds)
        test { }
        assertFalse(old.exists())
    }

    @Test
    fun `no name from the server leads elsewhere`() {
        fun name(name: String?) = fileName(asset(1, name))
        assertEquals("_.._etc_passwd", name("/../etc/passwd"))
        assertEquals("photo", name(".."))
        assertEquals("photo", name(null))
        assertEquals("video", fileName(asset(1, " ", isVideo = true)))
        assertEquals("Köln 1.jpg", name("Köln 1.jpg"))
        assertTrue(name("ü".repeat(300) + ".jpg").run { length == 80 && endsWith(".jpg") })
    }

    @Test
    fun `finds the type that all are of`() {
        assertEquals("image/jpeg", commonType(listOf("image/jpeg", "image/jpeg")))
        assertEquals("image/*", commonType(listOf("image/jpeg", "image/heic")))
        assertEquals("*/*", commonType(listOf("image/jpeg", "video/mp4")))
    }
}
