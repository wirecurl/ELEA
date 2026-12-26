package elea.android.ui.collections

import elea.store.CollectionSummary
import elea.store.Cover
import elea.store.Looked
import elea.store.PhotoCollection
import elea.store.Recognition
import elea.store.RecognitionState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RecognitionTest {
    private val done = Looked(RecognitionState.COMPLETE, Looked.Photos(read = 9, total = 9))
    private val begun = Looked(RecognitionState.WORKING, Looked.Photos(read = 3, total = 9))

    private fun told(
        contents: Looked = done,
        qrCodes: Looked = done,
    ) = Progress.Told(Recognition(contents, qrCodes))

    private fun blank(
        progress: Progress?,
        collection: PhotoCollection = PhotoCollection.RECEIPTS,
        hasEverything: Boolean? = true,
    ) = blankOf(collection, hasEverything, progress)

    @Test
    fun `a collection is empty only once every photo was looked at`() {
        assertEquals(Blank.EMPTY, blank(told()))
        assertEquals(Blank.SO_FAR, blank(told(contents = begun)))
        assertEquals("nobody goes on", Blank.SO_FAR, blank(told(begun.copy(state = RecognitionState.OFF))))
        assertEquals("not known yet", Blank.ASKING, blank(null))
        assertEquals("offline", Blank.SO_FAR, blank(Progress.Untold(isOffline = true)))
        assertEquals(Blank.SO_FAR, blank(Progress.Untold(isOffline = false)))
    }

    @Test
    fun `QR codes are looked for on their own`() {
        val codes = PhotoCollection.QR_CODES
        assertEquals(Blank.EMPTY, blank(told(contents = begun), codes))
        assertEquals(Blank.SO_FAR, blank(told(qrCodes = begun), codes))
        assertEquals(Blank.EMPTY, blank(told(qrCodes = begun)))
    }

    @Test
    fun `nothing is empty as long as the phone does not have all the server knows`() {
        assertEquals(Blank.FETCHING, blank(told(), hasEverything = false))
        assertEquals(Blank.ASKING, blank(told(), hasEverything = null))
    }

    @Test
    fun `what goes by the files needs nobody to look at the photos`() {
        for (progress in listOf(null, Progress.Untold(isOffline = true), told(begun, begun))) {
            assertEquals(Blank.EMPTY, blank(progress, PhotoCollection.SELFIES, hasEverything = null))
        }
    }

    @Test
    fun `a server that recognises nothing has nothing to finish`() {
        assertFalse(Progress.Told(null).isUnfinished)
        assertEquals(Blank.EMPTY, blank(Progress.Told(null)))
        assertTrue(told(qrCodes = begun).isUnfinished)
        assertTrue(told(contents = begun).isUnfinished)
        assertFalse(told().isUnfinished)
    }

    private fun summary(collection: PhotoCollection) = CollectionSummary(collection, count = 1, Cover(1, null))

    @Test
    fun `lists the collections by group, without those that have none`() {
        val all = PhotoCollection.entries.map(::summary)
        assertEquals(
            listOf(CollectionGroup.FOR_YOU, CollectionGroup.CONTENT, CollectionGroup.MEDIA_TYPES),
            inGroups(all, mayGrow = false).map { it.first },
        )
        assertEquals("each once", all.toSet(), inGroups(all, mayGrow = false).flatMap { it.second }.toSet())
        assertEquals(
            listOf(CollectionGroup.MEDIA_TYPES to listOf(summary(PhotoCollection.RAW))),
            inGroups(listOf(summary(PhotoCollection.RAW)), mayGrow = false),
        )
    }

    @Test
    fun `the contents are there without any while more may be found`() {
        assertEquals(
            listOf(CollectionGroup.CONTENT to emptyList<CollectionSummary>()),
            inGroups(emptyList(), mayGrow = true),
        )
        assertEquals(emptyList<Any>(), inGroups(emptyList(), mayGrow = false))
    }
}
