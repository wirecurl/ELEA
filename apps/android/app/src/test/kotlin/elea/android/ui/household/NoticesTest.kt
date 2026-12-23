package elea.android.ui.household

import elea.store.AlbumNotice
import elea.store.Notice
import elea.store.Notices
import org.junit.Assert.assertEquals
import org.junit.Test

class NoticesTest {
    private fun trash(
        id: String,
        at: Long,
    ) = Notice(id, listOf("Kim"), at, isSeen = false, inTrash = listOf(1), deleted = 0, previews = emptyList())

    private fun album(
        id: String,
        at: Long,
    ) = AlbumNotice(id, "a", "Lake", "Kim", canAdd = false, at, isSeen = false)

    private val notices =
        Notices(
            listOf(trash("late", 30), trash("early", 10)),
            enabled = true,
            listOf(album("latest", 40), album("between", 20)),
        )

    @Test
    fun `both kinds stand together, the newest first`() =
        assertEquals(listOf("latest", "late", "between", "early"), told(notices, isMember = true).map(Told::id))

    @Test
    fun `without a shared library there is only what albums tell of`() =
        assertEquals(listOf("latest", "between"), told(notices, isMember = false).map(Told::id))
}
