package elea.backup

import elea.media.Access
import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import elea.media.Hashed
import elea.media.MediaIndex
import elea.media.MediaKind
import elea.media.PRIMARY
import elea.media.Volume
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class ScannerTest {
    private val clock = Clock()
    private val phone = FakePhone(clock)
    private val directory: File = Files.createTempDirectory("record").toFile()
    private var record = open()
    private var settings = BackupSettings(on = true)

    private fun open() = record(clock, File(directory, "backup.db").path)

    @After
    fun close() {
        record.close()
        directory.deleteRecursively()
    }

    private fun scan() = Scanner(phone, record).scan(settings)

    private fun pending() = record.next(MediaKind.entries.toSet(), 100).map { it.name }

    /** As the engine leaves a file once the server has it. */
    private fun backUp() =
        record.next(MediaKind.entries.toSet(), 100).forEach { row ->
            val bytes = phone.open(row.key, row.kind, locations = true).readBytes()
            val hashed = Hashed(sha256(bytes), bytes.size.toLong())
            record.hashed(row, hashed, clock.millis, locations = true)
            record.uploaded(row.copy(sha256 = hashed.sha256), "asset", stripped = false)
        }

    private fun localIds() = record.files(PRIMARY).associate { it.key to it.localId }

    @Test
    fun `takes in only what changed`() {
        phone.add("a.jpg")
        assertTrue(scan())
        assertFalse(scan())

        phone.add("b.jpg")
        assertTrue(scan())

        assertEquals(setOf("a.jpg", "b.jpg"), pending().toSet())
    }

    @Test
    fun `a deleted file is no longer left`() {
        phone.add("a.jpg")
        val gone = phone.add("b.jpg")
        scan()
        phone.delete(gone)
        scan()

        assertEquals(listOf("a.jpg"), pending())
    }

    @Test
    fun `a file taken out of the trash is left again, one backed up is not`() {
        val key = phone.add("a.jpg")
        scan()
        clock.millis += 60_000
        backUp()
        val id = localIds()
        phone.change(key, folder = "elsewhere/")
        scan()
        assertEquals(0, record.backedUp().all)
        phone.change(key, folder = CAMERA_FOLDER)
        scan()

        assertEquals(emptyList<String>(), pending())
        assertEquals(1, record.backedUp().all)
        assertEquals(id, localIds())
    }

    @Test
    fun `another choice of folders is looked through from the start`() {
        phone.add("a.jpg")
        phone.add("chat.jpg", folder = "Pictures/Chat/")
        scan()
        assertEquals(listOf("a.jpg"), pending())

        settings = settings.copy(folders = setOf("Pictures/Chat/"))
        scan()

        assertEquals(listOf("chat.jpg"), pending())
    }

    @Test
    fun `photos picked later are found although they did not change`() {
        phone.access = phone.access.copy(photos = Access.SELECTED, videos = Access.SELECTED)
        val hidden = phone.add("a.jpg")
        phone.add("b.jpg")
        val everything = phone
        val seeing =
            object : MediaIndex by everything {
                var all = false

                override fun items(
                    volume: Volume,
                    folders: Set<String>,
                    after: Long?,
                ) = everything.items(volume, folders, after).filter { all || it.key != hidden }
            }
        Scanner(seeing, record).scan(settings)
        assertEquals(listOf("b.jpg"), pending())

        seeing.all = true
        Scanner(seeing, record).scan(settings)

        assertEquals(setOf("a.jpg", "b.jpg"), pending().toSet())
    }

    @Test
    fun `an edit is left again, a mark as favourite is not`() {
        val edited = phone.add("a.jpg")
        val marked = phone.add("b.jpg")
        scan()
        clock.millis += 60_000
        backUp()
        phone.change(edited, "other".encodeToByteArray(), modifiedSeconds = clock.millis / 1000)
        phone.change(marked)
        scan()

        assertEquals(listOf("a.jpg"), pending())
    }

    @Test
    fun `an edit of the same size in the second the file was read is noticed`() {
        for (generations in listOf(true, false)) {
            phone.generations = generations
            val key = phone.add("$generations.jpg", "one".encodeToByteArray())
            scan()
            clock.millis += 300
            backUp()
            phone.change(key, "two".encodeToByteArray())
            scan()

            assertEquals(listOf("$generations.jpg"), pending())
            clock.millis += 60_000
            backUp()
            scan()
            assertEquals("once is enough", emptyList<String>(), pending())
        }
    }

    @Test
    fun `without generations it still finds what is new, changed and gone`() {
        phone.generations = false
        val changed = phone.add("a.jpg")
        val gone = phone.add("b.jpg")
        scan()
        clock.millis += 60_000
        backUp()
        phone.change(changed, "longer than before".encodeToByteArray())
        phone.delete(gone)
        phone.add("c.jpg")
        scan()

        assertEquals(setOf("a.jpg", "c.jpg"), pending().toSet())
    }

    @Test
    fun `files keep their local ids when the media store gives new ids`() {
        val names = listOf("a.jpg", "b.jpg", "c.jpg")
        names.forEach { phone.add(it) }
        scan()
        clock.millis += 60_000
        backUp()
        val before = record.files(PRIMARY).associateBy { it.key }
        val expected = names.associateWith { before.getValue(phone.key(it)).localId }
        val old = names.associateWith { phone.key(it) }

        phone.reset()
        phone.add("new.jpg")
        scan()

        assertEquals(listOf("new.jpg"), pending())
        val after = record.files(PRIMARY).associateBy { it.key }
        assertEquals(expected, names.associateWith { after.getValue(phone.key(it)).localId })
        assertNotEquals(old, names.associateWith { phone.key(it) })
    }

    @Test
    fun `a file that is gone after a reset leaves no claim to its old id`() {
        phone.add("a.jpg")
        val deleted = phone.add("b.jpg")
        scan()
        backUp()
        phone.delete(deleted)
        phone.reset()
        val reused = phone.add("other.jpg")
        assertEquals("the new file has the id of the deleted one", deleted, reused)
        scan()

        assertEquals(listOf("other.jpg"), pending())
        assertEquals(2, record.files(PRIMARY).size)
    }

    @Test
    fun `a memory card that is taken out takes its files off the list until it is back`() {
        phone.mounted = listOf(PRIMARY, "1234-5678")
        phone.add("a.jpg")
        phone.add("card.jpg", volume = "1234-5678")
        scan()
        assertEquals(2, record.left().all)

        phone.mounted = listOf(PRIMARY)
        scan()
        assertEquals(listOf("a.jpg"), pending())
        assertEquals(1, record.left().all)

        phone.mounted = listOf(PRIMARY, "1234-5678")
        scan()
        assertEquals(2, record.left().all)
    }

    @Test
    fun `the record outlives the process`() {
        phone.add("a.jpg")
        scan()
        backUp()
        record.settings = settings.copy(onlyWhileCharging = true)
        record.belongTo("user", "device")
        record.lastRun = LastRun(1, 2, 3, 4, 5)
        record.toldOf = Waiting.SIGNED_OUT
        val files = record.files(PRIMARY)
        record.close()

        record = open()

        assertEquals(files, record.files(PRIMARY))
        assertTrue(record.settings.onlyWhileCharging)
        assertEquals("device", record.device)
        assertEquals(LastRun(1, 2, 3, 4, 5), record.lastRun)
        assertEquals(Waiting.SIGNED_OUT, record.toldOf)
        assertFalse(scan())
    }

    @Test
    fun `a change reported while the file is read is not lost`() {
        val key = phone.add("a.jpg", "one".encodeToByteArray())
        scan()
        val row = record.next(setOf(MediaKind.PHOTO), 1).single()
        phone.change(key, "two".encodeToByteArray(), modifiedSeconds = clock.millis / 1000 + 9)
        scan()

        record.hashed(row, Hashed(sha256("one".encodeToByteArray()), 3), clock.millis, locations = true)

        assertEquals(null, record.next(setOf(MediaKind.PHOTO), 1).single().sha256)
    }
}
