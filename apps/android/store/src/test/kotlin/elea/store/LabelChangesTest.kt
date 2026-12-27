package elea.store

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class LabelChangesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var changes: Changes

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        changes = Changes(database)
        apply(
            asset(1, rating = 5, keywords = listOf("Strand", "Zoo")),
            asset(2, rating = 2, keywords = listOf("STRAND")),
            asset(3),
        )
    }

    @After
    fun close() = database.close()

    private fun apply(vararg assets: String) =
        Mirror(database).apply(parsed(page(assets.toList(), listOf(library()))), changes.beginSync())

    private fun keys(vararg numbers: Int) =
        numbers
            .map { number ->
                database
                    .look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }
                    .single()
            }.toLongArray()

    private fun shown(number: Int) =
        database
            .look {
                it.query("SELECT rating, keywords FROM assets WHERE id = ?", id(number)) { row ->
                    (if (row.isNull(0)) null else row.getLong(0).toInt()) to keywordsOf(row.getText(1))
                }
            }.single()

    private fun relabel(
        change: LabelChange,
        vararg numbers: Int = intArrayOf(1, 2, 3),
    ) = changes.relabel(change, keys(*numbers))

    @Test
    fun `says how many have what`() {
        val shares = database.look { readLabelShares(it, keys(1, 2, 3)) }
        assertEquals(
            LabelShares(3, listOf(5 to 1, 2 to 1, null to 1), listOf("Strand" to 2, "Zoo" to 1)),
            shares,
        )
        assertEquals(LabelShares(0, emptyList(), emptyList()), database.look { readLabelShares(it, longArrayOf(99)) })
    }

    @Test
    fun `changes only what is named, and gives each photo back what it had`() {
        val undo = checkNotNull(relabel(LabelChange(stars = 3, add = listOf("strand"), remove = listOf("zoo"))))
        assertEquals(3, undo.count)
        assertEquals(3 to listOf("Strand"), shown(1))
        assertEquals("keeps its spelling", 3 to listOf("STRAND"), shown(2))
        assertEquals(3 to listOf("strand"), shown(3))

        assertEquals(LabelsRestored(back = 3, kept = 0), changes.enqueue(undo))
        assertEquals(5 to listOf("Strand", "Zoo"), shown(1))
        assertEquals(2 to listOf("STRAND"), shown(2))
        assertEquals(null to emptyList<String>(), shown(3))
    }

    @Test
    fun `takes all stars away`() {
        val undo = checkNotNull(relabel(LabelChange(stars = 0)))
        assertEquals("one had none", 2, undo.count)
        assertEquals(listOf(null, null, null), (1..3).map { shown(it).first })
    }

    @Test
    fun `says and queues nothing where all is like that already`() {
        assertNull(relabel(LabelChange(stars = 5, add = listOf("ZOO"), remove = listOf("Boot")), 1))
        assertNull(relabel(LabelChange()))
        assertEquals(0, changes.waiting())
        assertThrows(IllegalArgumentException::class.java) { relabel(LabelChange(stars = 6)) }
    }

    @Test
    fun `leaves alone what was changed since or is gone, and says so`() {
        val undo = checkNotNull(relabel(LabelChange(stars = 4)))
        changes.label(keys(1).single(), "Boot", belongs = true)
        changes.enqueue(Change.TRASH, keys(2))
        assertEquals(LabelsRestored(back = 1, kept = 2), changes.enqueue(undo))
        assertEquals(4 to listOf("Boot", "Strand", "Zoo"), shown(1))
        assertEquals(null, shown(3).first)
        assertEquals("a second time there is nothing left to do", LabelsRestored(0, 3), changes.enqueue(undo))
    }

    @Test
    fun `can be taken back once the server has it`() {
        val undo = checkNotNull(relabel(LabelChange(stars = 4, add = listOf("Boot")), 3))
        generateSequence { changes.next()?.also { changes.sent(it.id) } }.count()
        apply(asset(3, rating = 4, keywords = listOf("Boot")))
        assertEquals(LabelsRestored(back = 1, kept = 0), changes.enqueue(undo))
        assertEquals(null to emptyList<String>(), shown(3))
        assertEquals(2, changes.waiting())
    }

    @Test
    fun `asks the server for no more photos at once than it takes`() {
        apply(*(1..1001).map { asset(it) }.toTypedArray())
        val keys = database.look { it.query("SELECT key FROM assets") { row -> row.getLong(0) } }.toLongArray()
        val undo = checkNotNull(changes.relabel(LabelChange(stars = 1), keys))
        assertEquals(1001 to 2, undo.count to changes.waiting())
    }
}
