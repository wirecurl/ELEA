package elea.android.ui.photos

import androidx.compose.foundation.ScrollState
import elea.android.R
import elea.android.ui.photos.viewer.ViewerState
import elea.store.AlbumEntry
import elea.store.Change
import elea.store.PhotoContent
import elea.store.Timeline
import elea.store.TimelineView
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SelectionTest {
    private val timeline = timelineOf(*daily(10L..19L))
    private val selection = Selection()

    private fun shown() = (0 until timeline.size).filter { selection.contains(timeline, it) }

    @Test
    fun `picks and drops single photos`() {
        selection.toggle(12)
        selection.toggle(13)
        selection.toggle(12)
        assertEquals(setOf(13L), selection.keys)
        assertEquals(listOf(3), shown())
        selection.toggle(13)
        assertTrue(selection.isEmpty)
    }

    @Test
    fun `a finger that goes back drops what it went over`() {
        selection.toggle(15)
        selection.beginSweep(timeline, 2)
        assertTrue(selection.sweepTo(timeline, 6))
        assertFalse("nothing new", selection.sweepTo(timeline, 6))
        assertEquals(listOf(2, 3, 4, 5, 6), shown())
        selection.sweepTo(timeline, 1)
        assertEquals("what was picked before stays", listOf(1, 2, 5), shown())
        assertEquals(setOf(11L, 12L, 15L), selection.keys)
        selection.endSweep()
        assertEquals(setOf(11L, 12L, 15L), selection.keys)
    }

    @Test
    fun `a finger that begins on a picked photo drops`() {
        (12L..16L).forEach(selection::toggle)
        selection.beginSweep(timeline, 4)
        selection.sweepTo(timeline, 5)
        selection.endSweep()
        assertEquals(setOf(12L, 13L, 16L), selection.keys)
    }

    @Test
    fun `a sweep goes on when photos arrive meanwhile`() {
        selection.beginSweep(timeline, 0)
        selection.sweepTo(timeline, 1)
        val more = timelineOf(*daily(8L..19L))
        assertTrue(selection.sweepTo(more, 4))
        selection.sweepTo(more, 5)
        selection.endSweep()
        assertEquals(setOf(10L, 11L, 12L, 13L), selection.keys)
    }

    @Test
    fun `picks a month, and drops it once all of it is picked`() {
        selection.toggle(11)
        selection.toggle(timeline, 0..2)
        assertEquals(setOf(10L, 11L, 12L), selection.keys)
        selection.toggle(timeline, 0..2)
        assertTrue(selection.isEmpty)
    }

    @Test
    fun `forgets photos that are gone`() {
        listOf(11L, 12L).forEach(selection::toggle)
        selection.retain(timelineOf(*daily(12L..19L)))
        assertEquals(setOf(12L), selection.keys)
    }

    @Test
    fun `sums up what is picked`() {
        val timeline =
            timelineOf(
                *daily(1L..6L),
                flags =
                    mapOf(
                        1L to Timeline.FAVOURITE,
                        2L to Timeline.FAVOURITE + Timeline.SHARED,
                        3L to Timeline.SHARED + Timeline.FOREIGN,
                        4L to Timeline.ARCHIVED,
                        5L to Timeline.FOREIGN,
                        6L to Timeline.PHONE,
                    ),
                stacks = mapOf(2L to 3, 4L to 5),
            )
        assertEquals(picked(2, photos = 4, favourites = true, anyShared = true), pickedOf(timeline) { it < 2 })
        assertEquals(
            picked(2, photos = 4, anyShared = true, allShared = true, foreign = true),
            pickedOf(timeline) { it in 1..2 },
        )
        assertEquals(picked(1, photos = 5, archived = true), pickedOf(timeline) { it == 3 })
        assertEquals(
            "only shared ones have to stay where they are",
            picked(2, photos = 6),
            pickedOf(timeline) { it in 3..4 },
        )
        assertEquals(picked(1, photos = 5, archived = true), pickedOf(timeline, 3..3) { true })
        assertEquals(picked(2, onlyOnPhone = 1), pickedOf(timeline) { it >= 4 })
        assertNull(pickedOf(timeline) { false })
    }

    private fun picked(
        count: Int,
        photos: Int = count,
        favourites: Boolean = false,
        archived: Boolean = false,
        anyShared: Boolean = false,
        allShared: Boolean = false,
        foreign: Boolean = false,
        onlyOnPhone: Int = 0,
        videos: Int = 0,
    ) = Picked(count, photos, favourites, archived, anyShared, allShared, foreign, onlyOnPhone, videos)

    private val ofEdits = setOf(Action.EDIT, Action.TURN_LEFT, Action.TURN_RIGHT)

    /** What has tests of its own. */
    private val others =
        ofEdits +
            setOf(
                Action.SLIDESHOW,
                Action.COMPARE,
                Action.COMPARE_NEARBY,
                Action.COPY_COLOUR,
                Action.PASTE_COLOUR,
                Action.HIDE,
            )

    private fun offered(
        view: TimelineView,
        picked: Picked,
        isMember: Boolean = false,
    ) = actionsFor(view, picked, isMember, alone = true).map { it.action } - others

    @Test
    fun `offers what each view allows`() {
        assertEquals(
            listOf(Action.FAVOURITE, Action.SEND, Action.ADD_TO_ALBUM, Action.ARCHIVE, Action.TRASH),
            offered(TimelineView.LIBRARY, picked(1)),
        )
        assertEquals(
            listOf(Action.UNFAVOURITE, Action.SEND, Action.ADD_TO_ALBUM, Action.UNARCHIVE, Action.TRASH),
            offered(TimelineView.ARCHIVE, picked(1, favourites = true, archived = true)),
        )
        assertEquals(
            listOf(Action.RESTORE),
            offered(TimelineView.TRASH, picked(1, favourites = true), isMember = true),
        )
    }

    @Test
    fun `an album also lets its photos go, and has archived ones`() {
        val album = TimelineView.Album("a")
        assertEquals(
            listOf(
                Action.FAVOURITE,
                Action.SEND,
                Action.ADD_TO_ALBUM,
                Action.REMOVE_FROM_ALBUM,
                Action.ARCHIVE,
                Action.TRASH,
            ),
            offered(album, picked(2)),
        )
        assertEquals(Action.UNARCHIVE, offered(album, picked(1, archived = true))[4])
    }

    @Test
    fun `what is only seen through an album can at most be shown, saved and taken out of it`() {
        fun entry(
            removes: Boolean = true,
            saves: Boolean = true,
        ) = AlbumEntry("Kim", canRemove = removes, canSave = saves)
        val beyond = 1L shl 62
        val timeline =
            timelineOf(
                *daily(listOf(1L, beyond, beyond + 1)),
                entries = listOf(entry(), entry(removes = false), entry(saves = false)),
            )
        val album = TimelineView.Album("a")

        fun offers(
            vararg indices: Int,
            takenOut: Boolean = true,
        ) = pickedOf(timeline) { it in indices }?.let { actionsFor(album, it, isMember = true, takenOut = takenOut) }

        assertEquals(
            listOf(
                Offer(Action.SEND),
                Offer(Action.REMOVE_FROM_ALBUM, R.string.album_remove_forbidden),
                Offer(Action.SLIDESHOW),
            ),
            offers(1),
        )
        assertEquals(
            "with one of the user's own as well",
            listOf(
                Offer(Action.SEND, R.string.album_downloads_forbidden),
                Offer(Action.REMOVE_FROM_ALBUM),
                Offer(Action.SLIDESHOW),
                Offer(Action.COMPARE),
            ),
            offers(0, 2),
        )
        assertEquals(
            "one that fills itself",
            listOf(Offer(Action.SEND), Offer(Action.SLIDESHOW)),
            offers(1, takenOut = false),
        )
        assertTrue("the user's own", offers(0).orEmpty().map { it.action }.contains(Action.FAVOURITE))
    }

    @Test
    fun `a photo of the user's own that others put into an album stays there`() {
        val picked = picked(1).copy(allRemovable = false)
        val offers = actionsFor(TimelineView.Album("a"), picked, isMember = false)
        assertEquals(
            Offer(Action.REMOVE_FROM_ALBUM, R.string.album_remove_forbidden),
            offers.single { it.action == Action.REMOVE_FROM_ALBUM },
        )
        assertFalse(
            "one that fills itself has none to take out",
            actionsFor(TimelineView.Album("a"), picked, isMember = false, takenOut = false)
                .any { it.action == Action.REMOVE_FROM_ALBUM },
        )
    }

    @Test
    fun `a single photo can be the cover of the album, also one of somebody else`() {
        fun offers(
            picked: Picked,
            cover: Action? = Action.USE_AS_COVER,
        ) = actionsFor(TimelineView.Album("a"), picked, isMember = false, cover = cover).map { it.action }

        val ofCover = setOf(Action.USE_AS_COVER, Action.RESET_COVER)
        assertEquals(Action.USE_AS_COVER, offers(picked(1)).single { it in ofCover })
        assertEquals(Action.RESET_COVER, offers(picked(1), Action.RESET_COVER).single { it in ofCover })
        assertEquals(
            listOf(Action.SEND, Action.USE_AS_COVER, Action.REMOVE_FROM_ALBUM, Action.SLIDESHOW),
            offers(picked(1).copy(onlyInAlbum = 1)),
        )
        assertTrue("of several there is none", offers(picked(2)).none { it in ofCover })
        assertTrue("others than the owner choose none", offers(picked(1), cover = null).none { it in ofCover })
        assertTrue("the server does not have it", offers(picked(1, onlyOnPhone = 1)).none { it in ofCover })
    }

    @Test
    fun `in a collection of a content photos can be said not to show it`() {
        for ((content, action) in listOf(
            PhotoContent.DOCUMENT to Action.NOT_A_DOCUMENT,
            PhotoContent.RECEIPT to Action.NOT_A_RECEIPT,
            PhotoContent.HANDWRITING to Action.NO_HANDWRITING,
            PhotoContent.ILLUSTRATION to Action.NOT_AN_ILLUSTRATION,
        )) {
            val offers = actionsFor(TimelineView.LIBRARY, picked(2), isMember = false, ofContent = content)
            assertEquals("first of all", Offer(action), offers.first())
            assertTrue("of all its photos in a stack", action.takesStacks)
            assertEquals(1, offers.count { it.action.denies != null })
        }
        val local =
            actionsFor(TimelineView.LIBRARY, picked(1, onlyOnPhone = 1), false, ofContent = PhotoContent.RECEIPT)
        assertTrue("the server does not have it", local.none { it.action.denies != null })
    }

    @Test
    fun `what one photo was recognised as can be corrected where anything is recognised`() {
        fun isOffered(
            picked: Picked,
            view: TimelineView = TimelineView.LIBRARY,
            alone: Boolean = false,
            recognises: Boolean = true,
        ) = actionsFor(view, picked, isMember = true, alone = alone, recognises = recognises)
            .any { it.action == Action.CORRECT_CONTENT }
        assertTrue(isOffered(picked(1)))
        assertFalse("for one at a time", isOffered(picked(2)))
        assertFalse("a video is not looked at", isOffered(picked(1, videos = 1)))
        assertFalse(isOffered(picked(1, onlyOnPhone = 1)))
        assertFalse("seen through an album of others alone", isOffered(picked(1).copy(onlyInAlbum = 1)))
        assertFalse(isOffered(picked(1), TimelineView.TRASH))
        assertFalse("its information has it", isOffered(picked(1), alone = true))
        assertFalse(isOffered(picked(1), recognises = false))
    }

    @Test
    fun `on the page of a person photos can be said to show somebody else`() {
        val offers = actionsFor(TimelineView.LIBRARY, picked(2), isMember = false, ofPerson = true)
        assertEquals(
            listOf(
                Action.NOT_THIS_PERSON,
                Action.FAVOURITE,
                Action.SEND,
                Action.ADD_TO_ALBUM,
                Action.ARCHIVE,
                Action.TRASH,
                Action.SOMEBODY_ELSE,
                Action.SLIDESHOW,
                Action.COMPARE,
                Action.TURN_LEFT,
                Action.TURN_RIGHT,
                Action.LOOK,
                Action.COPY_COLOUR,
                Action.PASTE_COLOUR,
                Action.CORRECT_TIME,
                Action.CORRECT_LOCATION,
                Action.HIDE,
            ),
            offers.map { it.action },
        )
        assertEquals(
            listOf(Action.NOT_THIS_PERSON, Action.FAVOURITE, Action.TRASH),
            arranged(offers, 4).buttons.map { it.action },
        )
    }

    @Test
    fun `picked photos get a look, one that is open gets it in the editor`() {
        fun looks(
            picked: Picked,
            view: TimelineView = TimelineView.LIBRARY,
            alone: Boolean = false,
        ) = actionsFor(view, picked, isMember = true, alone = alone).filter { it.action == Action.LOOK }

        val offer = listOf(Offer(Action.LOOK))
        assertEquals(offer, looks(picked(1)))
        assertEquals("videos are left out", offer, looks(picked(3, videos = 2)))
        assertEquals(listOf(Offer(Action.LOOK, R.string.look_only_photos)), looks(picked(2, videos = 2)))
        assertEquals(listOf(Offer(Action.LOOK, R.string.edit_not_backed_up)), looks(picked(2, onlyOnPhone = 1)))
        assertEquals(emptyList<Offer>(), looks(picked(1), alone = true))
        assertEquals(emptyList<Offer>(), looks(picked(1, onlyOnPhone = 1), alone = true))
        assertEquals(emptyList<Offer>(), looks(picked(2), TimelineView.TRASH))
        val seen = picked(2).copy(onlyInAlbum = 1)
        assertEquals("nor can they be turned", emptyList<Offer>(), looks(seen, TimelineView.Album("a")))
    }

    @Test
    fun `light and colour are copied from one photo and pasted into any number, or the menu says why not`() {
        fun colours(
            picked: Picked,
            alone: Boolean = false,
            hasColour: Boolean = true,
        ) = actionsFor(TimelineView.LIBRARY, picked, isMember = true, alone = alone, hasColour = hasColour)
            .filter { it.action == Action.COPY_COLOUR || it.action == Action.PASTE_COLOUR }
            .map { it.obstacle }

        val (several, none) = R.string.colour_copy_several to R.string.colour_paste_none
        val (videos, phone) = R.string.colour_only_photos to R.string.edit_not_backed_up
        for (alone in listOf(true, false)) {
            assertEquals(listOf(null, null), colours(picked(1), alone))
            assertEquals(listOf(null, none), colours(picked(1), alone, hasColour = false))
        }
        assertEquals(listOf(several, null), colours(picked(3)))
        assertEquals("the one photo among videos", listOf(null, null), colours(picked(3, videos = 2)))
        assertEquals(listOf(videos, videos), colours(picked(2, videos = 2), hasColour = false))
        assertEquals(
            "a video that is open has neither",
            emptyList<Int?>(),
            colours(picked(1, videos = 1), alone = true),
        )
        assertEquals(listOf(phone, phone), colours(picked(2, onlyOnPhone = 1)))
        val seen = picked(2).copy(onlyInAlbum = 1)
        assertEquals("nor can they be turned", emptyList<Int?>(), colours(seen))
    }

    @Test
    fun `a member moves photos to where they are not yet`() {
        fun moves(picked: Picked) =
            actionsFor(TimelineView.LIBRARY, picked, isMember = true, alone = true)
                .filter { it.action.onlyInMenu && it.action !in others }
        assertEquals(listOf(Offer(Action.SHARE)), moves(picked(1)))
        assertEquals(listOf(Offer(Action.UNSHARE)), moves(picked(1, anyShared = true, allShared = true)))
        assertEquals(
            "some of both",
            listOf(Offer(Action.SHARE), Offer(Action.UNSHARE)),
            moves(picked(2, anyShared = true)),
        )
        assertEquals(
            "someone else's stay, and it says why",
            listOf(Offer(Action.UNSHARE, R.string.move_not_contributor)),
            moves(picked(2, anyShared = true, allShared = true, foreign = true)),
        )
    }

    private fun arranged(
        room: Int,
        vararg actions: Action,
    ) = arranged(actions.map(::Offer), room).let { (buttons, menu) ->
        buttons.map { it.action } to menu.map { it.action }
    }

    @Test
    fun `what hides, moves or corrects a photo takes all of its stack, anything else only what is seen`() {
        assertEquals(
            setOf(
                Action.NOT_THIS_PERSON,
                Action.SOMEBODY_ELSE,
                Action.NOT_A_DOCUMENT,
                Action.NOT_A_RECEIPT,
                Action.NO_HANDWRITING,
                Action.NOT_AN_ILLUSTRATION,
                Action.CORRECT_TIME,
                Action.CORRECT_LOCATION,
                Action.ARCHIVE,
                Action.UNARCHIVE,
                Action.TRASH,
                Action.SHARE,
                Action.UNSHARE,
            ),
            Action.entries.filter { it.takesStacks }.toSet(),
        )
    }

    @Test
    fun `what fits is in the bar, and the trash always is`() {
        val main = arrayOf(Action.FAVOURITE, Action.ADD_TO_ALBUM, Action.ARCHIVE, Action.TRASH)
        assertEquals(main.toList() to emptyList<Action>(), arranged(4, *main))
        assertEquals(
            listOf(Action.FAVOURITE, Action.ADD_TO_ALBUM, Action.TRASH) to listOf(Action.ARCHIVE, Action.SHARE),
            arranged(4, *main, Action.SHARE),
        )
        assertEquals(main.toList() to listOf(Action.SHARE), arranged(5, *main, Action.SHARE))
        assertEquals(listOf(Action.RESTORE) to emptyList<Action>(), arranged(4, Action.RESTORE))
        assertEquals(
            listOf(Action.FAVOURITE, Action.ADD_TO_ALBUM, Action.TRASH) to
                listOf(Action.REMOVE_FROM_ALBUM, Action.ARCHIVE),
            arranged(4, Action.FAVOURITE, Action.ADD_TO_ALBUM, Action.REMOVE_FROM_ALBUM, Action.ARCHIVE, Action.TRASH),
        )
    }

    @Test
    fun `a move takes only what is not there, and cannot be undone for what someone else added`() {
        val timeline =
            timelineOf(
                *daily(1L..4L),
                flags =
                    mapOf(
                        2L to Timeline.SHARED,
                        3L to Timeline.SHARED + Timeline.FOREIGN,
                        4L to Timeline.FOREIGN,
                    ),
            )

        fun move(
            change: Change,
            vararg keys: Long,
        ) = moveOf(timeline, keys.toSet(), change).let { it.keys.toList() to it.canUndo }
        assertEquals(listOf(1L) to true, move(Change.SHARE, 1, 2, 3))
        assertEquals("left over from a library that was dissolved", listOf(1L, 4L) to false, move(Change.SHARE, 1, 4))
        assertEquals(listOf(2L) to true, move(Change.UNSHARE, 1, 2))
    }

    @Test
    fun `a slideshow is in the menu of every view but the trash, backed up or not`() {
        fun offers(
            view: TimelineView,
            onlyOnPhone: Int = 0,
        ) = Offer(Action.SLIDESHOW) in arranged(actionsFor(view, picked(3, onlyOnPhone = onlyOnPhone), false), 9).menu

        assertTrue(offers(TimelineView.LIBRARY))
        assertTrue(offers(TimelineView.ARCHIVE))
        assertTrue(offers(TimelineView.Album("a")))
        assertTrue(offers(TimelineView.LIBRARY, onlyOnPhone = 3))
        assertFalse(offers(TimelineView.TRASH))
    }

    @Test
    fun `what the server does not have is only shared, or deleted without anything else`() {
        fun offered(
            onlyOnPhone: Int,
            deletes: Boolean = true,
            isMember: Boolean = false,
        ) = actionsFor(
            TimelineView.LIBRARY,
            picked(3, onlyOnPhone = onlyOnPhone),
            isMember,
            deletes,
            alone = true,
        ).filter { it.action !in others }
        assertEquals(listOf(Offer(Action.SEND)), offered(onlyOnPhone = 1))
        assertEquals(listOf(Offer(Action.SEND), Offer(Action.DELETE_FROM_PHONE)), offered(onlyOnPhone = 3))
        assertEquals("Android 10 cannot", listOf(Offer(Action.SEND)), offered(onlyOnPhone = 3, deletes = false))
        assertEquals(
            "a member is told what a move waits for",
            listOf(Offer(Action.SEND), Offer(Action.SHARE, R.string.move_not_backed_up)),
            offered(onlyOnPhone = 1, isMember = true),
        )
    }

    @Test
    fun `hiding is in the menu wherever a photo is the user's to see, once it is backed up`() {
        fun offered(
            view: TimelineView,
            picked: Picked = picked(3),
            alone: Boolean = false,
        ) = arranged(actionsFor(view, picked, isMember = false, alone = alone), 9).menu.filter {
            it.action == Action.HIDE
        }

        val views = listOf(TimelineView.LIBRARY, TimelineView.FAVOURITES, TimelineView.ARCHIVE, TimelineView.Album("a"))
        for (view in views) {
            assertEquals(listOf(Offer(Action.HIDE)), offered(view))
            assertEquals("the viewer", listOf(Offer(Action.HIDE)), offered(view, alone = true))
        }
        assertEquals(emptyList<Offer>(), offered(TimelineView.TRASH))
        assertEquals(
            "one of them",
            listOf(Offer(Action.HIDE, R.string.hide_not_backed_up)),
            offered(TimelineView.LIBRARY, picked(3, onlyOnPhone = 1)),
        )
        val ofOthers = picked(3).copy(onlyInAlbum = 1)
        assertEquals("what others show", emptyList<Offer>(), offered(TimelineView.Album("a"), ofOthers))
    }

    @Test
    fun `stars and keywords of picked photos are changed once they are backed up, on a server that has them`() {
        fun offered(
            picked: Picked = picked(3),
            alone: Boolean = false,
            hasLabels: Boolean = true,
        ) = actionsFor(TimelineView.LIBRARY, picked, isMember = false, alone = alone, hasLabels = hasLabels)
            .filter { it.action == Action.LABELS }
        assertEquals(listOf(Offer(Action.LABELS)), offered())
        assertEquals(
            listOf(Offer(Action.LABELS, R.string.labels_not_backed_up)),
            offered(picked(3, onlyOnPhone = 1)),
        )
        assertEquals("the viewer has them in its information", emptyList<Offer>(), offered(alone = true))
        assertEquals(emptyList<Offer>(), offered(hasLabels = false))
    }

    @Test
    fun `when and where photos were taken is corrected in every view but the trash, once they are backed up`() {
        val corrections = setOf(Action.CORRECT_TIME, Action.CORRECT_LOCATION)

        fun offered(
            view: TimelineView,
            onlyOnPhone: Int = 0,
            alone: Boolean = false,
        ) = actionsFor(view, picked(3, onlyOnPhone = onlyOnPhone), isMember = false, alone = alone)
            .filter { it.action in corrections }
        for (view in listOf(TimelineView.LIBRARY, TimelineView.ARCHIVE, TimelineView.Album("a"))) {
            assertEquals(listOf(Offer(Action.CORRECT_TIME), Offer(Action.CORRECT_LOCATION)), offered(view))
        }
        assertEquals(emptyList<Offer>(), offered(TimelineView.TRASH))
        assertEquals(
            "one of them",
            List(2) { R.string.correct_not_backed_up },
            offered(TimelineView.LIBRARY, 1).map { it.obstacle },
        )
        assertEquals("the viewer", emptyList<Offer>(), offered(TimelineView.LIBRARY, alone = true))
        assertEquals("the viewer", emptyList<Offer>(), offered(TimelineView.LIBRARY, 1, alone = true))
    }

    @Test
    fun `a photo with a new key stays picked and open`() =
        runTest {
            val state = PhotosState(GridState(), selection, ViewerState(key = -2, order = 0), ScrollState(0))
            state.show(timelineOf(*daily(listOf(-1L, -2L, -3L))), stackOf = { null }) {
                error("nothing is gone")
            }
            listOf(-1L, -2L, -3L).forEach(selection::toggle)
            val asked = mutableListOf<Long>()

            state.show(timelineOf(*daily(listOf(-1L, 7L))), stackOf = { null }) { key ->
                asked += key
                7L.takeIf { key == -2L }
            }

            assertEquals(setOf(-2L, -3L), asked.toSet())
            assertEquals(setOf(-1L, 7L), selection.keys)
            assertEquals(7L, state.viewer.key)
        }

    @Test
    fun `photos are edited in every view but the trash, once they are backed up`() {
        val (turns, all) = listOf(Action.TURN_LEFT, Action.TURN_RIGHT).let { it to listOf(Action.EDIT) + it }

        fun offered(
            picked: Picked,
            view: TimelineView = TimelineView.LIBRARY,
            alone: Boolean = false,
        ) = actionsFor(view, picked, isMember = false, alone = alone).filter { it.action in ofEdits }
        assertEquals("many are only turned", turns.map(::Offer), offered(picked(3)))
        assertEquals("videos among them stay as they are", turns.map(::Offer), offered(picked(3, videos = 2)))
        assertEquals(turns.map { Offer(it, R.string.edit_only_photos) }, offered(picked(3, videos = 3)))
        assertEquals(turns.map { Offer(it, R.string.edit_not_backed_up) }, offered(picked(3, onlyOnPhone = 1)))
        assertEquals(emptyList<Offer>(), offered(picked(3), TimelineView.TRASH))
        assertEquals("an open photo", all.map(::Offer), offered(picked(1), alone = true))
        assertEquals("an open video", emptyList<Offer>(), offered(picked(1, videos = 1), alone = true))
        assertEquals(
            "a photo that is only on the phone",
            listOf(Offer(Action.EDIT, R.string.edit_not_backed_up)),
            offered(picked(1, onlyOnPhone = 1), alone = true),
        )
    }

    @Test
    fun `copies to pass on are made of what is the user's and backed up, where the server makes any`() {
        fun offered(
            picked: Picked = picked(3),
            view: TimelineView = TimelineView.LIBRARY,
            alone: Boolean = false,
            copies: Boolean = true,
        ) = arranged(actionsFor(view, picked, isMember = false, alone = alone, copies = copies), 9).menu.filter {
            it.action == Action.COPIES
        }

        for (view in listOf(TimelineView.LIBRARY, TimelineView.ARCHIVE, TimelineView.Album("a"))) {
            assertEquals(listOf(Offer(Action.COPIES)), offered(view = view))
            assertEquals("the viewer", listOf(Offer(Action.COPIES)), offered(picked(1, videos = 1), view, alone = true))
        }
        assertEquals("an older server", emptyList<Offer>(), offered(copies = false))
        assertEquals(emptyList<Offer>(), offered(view = TimelineView.TRASH))
        val ofOthers = picked(3).copy(onlyInAlbum = 1)
        assertEquals("what others show", emptyList<Offer>(), offered(ofOthers, TimelineView.Album("a")))
        assertEquals(
            "one of them",
            listOf(Offer(Action.COPIES, R.string.copies_not_backed_up)),
            offered(picked(3, onlyOnPhone = 1)),
        )
        assertEquals(listOf(Offer(Action.COPIES)), offered(picked(500)))
        assertEquals(listOf(Offer(Action.COPIES, R.string.copies_too_many)), offered(picked(501)))
    }

    @Test
    fun `an open video is trimmed where the server does that, once it is backed up`() {
        fun offered(
            picked: Picked,
            trims: Boolean = true,
            alone: Boolean = true,
        ) = actionsFor(TimelineView.LIBRARY, picked, isMember = false, alone = alone, trims = trims)
            .filter { it.action == Action.TRIM }
        val video = picked(1, videos = 1)
        assertEquals(listOf(Offer(Action.TRIM)), offered(video))
        assertEquals(emptyList<Offer>(), offered(video, trims = false))
        assertEquals("the bar of picked ones has no editor", emptyList<Offer>(), offered(video, alone = false))
        assertEquals(emptyList<Offer>(), offered(picked(1)))
        assertEquals(
            listOf(Offer(Action.TRIM, R.string.trim_not_backed_up)),
            offered(picked(1, videos = 1, onlyOnPhone = 1)),
        )
    }

    @Test
    fun `what cannot be done is in the menu, where it says why`() {
        val offers = listOf(Offer(Action.SEND), Offer(Action.EDIT, R.string.edit_not_backed_up))
        assertEquals(Arranged(offers.take(1), offers.drop(1)), arranged(offers, 5))
    }

    @Test
    fun `only an edited photo goes back to its original`() {
        fun offered(isEdited: Boolean) =
            actionsFor(TimelineView.LIBRARY, picked(1), isMember = false, alone = true, isEdited = isEdited)
        assertTrue(Offer(Action.RESET_EDIT) in offered(isEdited = true))
        assertFalse(Offer(Action.RESET_EDIT) in offered(isEdited = false))
    }

    @Test
    fun `a photo open alone can be looked at as its versions, if it has any`() {
        fun offers(
            picked: Picked = picked(1),
            hasVersions: Boolean = true,
            alone: Boolean = true,
            view: TimelineView = TimelineView.LIBRARY,
        ) = Offer(Action.VERSIONS) in
            arranged(actionsFor(view, picked, isMember = false, alone = alone, hasVersions = hasVersions), 9).menu
        assertTrue(offers())
        assertFalse(offers(hasVersions = false))
        assertFalse("in the grid there is no room for them", offers(alone = false))
        assertFalse(offers(picked(1, videos = 1)))
        assertFalse(offers(picked(1, onlyOnPhone = 1)))
        assertFalse(offers(view = TimelineView.TRASH))
    }
}
