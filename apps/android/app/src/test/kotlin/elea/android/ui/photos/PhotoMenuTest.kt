package elea.android.ui.photos

import elea.android.R
import elea.store.TimelineView
import org.junit.Assert.assertEquals
import org.junit.Test

class PhotoMenuTest {
    private val photo =
        Picked(
            count = 1,
            photos = 1,
            allFavourites = false,
            allArchived = false,
            anyShared = false,
            allShared = false,
            anyForeign = false,
            onlyOnPhone = 0,
        )

    private fun menu(
        picked: Picked = photo,
        view: TimelineView = TimelineView.LIBRARY,
        isEdited: Boolean = false,
    ) = menuOf(actionsFor(view, picked, isMember = true), isVideo = picked.videos > 0, isEdited)

    private fun List<List<Offer>>.actions() = map { group -> group.map { it.action } }

    @Test
    fun `has what the bar has and the editor, in the order of the web app`() {
        assertEquals(
            listOf(
                listOf(Action.SLIDESHOW),
                listOf(Action.FAVOURITE, Action.ADD_TO_ALBUM),
                listOf(
                    Action.EDIT,
                    Action.TURN_LEFT,
                    Action.TURN_RIGHT,
                    Action.LOOK,
                    Action.COPY_COLOUR,
                    Action.PASTE_COLOUR,
                ),
                listOf(Action.CORRECT_TIME, Action.CORRECT_LOCATION),
                listOf(Action.ARCHIVE, Action.HIDE, Action.SHARE, Action.SEND),
                listOf(Action.TRASH),
            ),
            menu().actions(),
        )
    }

    @Test
    fun `has a place for everything there is to do`() {
        val ofMenu = setOf(Action.EDIT, Action.RESET_EDIT)
        val offers = Action.entries.filter { it !in ofMenu }.map { Offer(it) }
        val all = menuOf(offers, isVideo = false, isEdited = true).actions().flatten()
        assertEquals(Action.entries.toSet(), all.toSet())
        assertEquals("each once", Action.entries.size, all.size)
    }

    @Test
    fun `offers the way back for an edited photo only`() {
        assertEquals(
            listOf(Action.LOOK, Action.COPY_COLOUR, Action.PASTE_COLOUR, Action.RESET_EDIT),
            menu(isEdited = true).actions()[2].takeLast(4),
        )
    }

    @Test
    fun `a video has nothing that is for photos alone`() {
        val actions = menu(photo.copy(videos = 1)).actions()
        assertEquals(listOf(Action.CORRECT_TIME, Action.CORRECT_LOCATION), actions[2])
    }

    @Test
    fun `says why what is only on the phone cannot be edited`() {
        val offers = menu(photo.copy(onlyOnPhone = 1)).flatten()
        assertEquals(R.string.edit_not_backed_up, offers.single { it.action == Action.EDIT }.obstacle)
    }

    @Test
    fun `has no more than a photo allows where it is`() {
        assertEquals(listOf(listOf(Action.RESTORE)), menu(view = TimelineView.TRASH, isEdited = true).actions())
        assertEquals(
            "of somebody else, in an album",
            listOf(listOf(Action.SLIDESHOW), listOf(Action.REMOVE_FROM_ALBUM), listOf(Action.SEND)),
            menu(photo.copy(onlyInAlbum = 1), TimelineView.Album("a"), isEdited = true).actions(),
        )
    }
}
