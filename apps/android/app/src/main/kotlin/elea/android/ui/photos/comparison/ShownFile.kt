package elea.android.ui.photos.comparison

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.os.ParcelFileDescriptor
import androidx.compose.ui.geometry.Rect
import elea.android.ui.photos.HELD_WHOLE
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.decodeWithin
import elea.android.ui.photos.decoding
import elea.android.ui.photos.edit.CloseUp
import elea.android.ui.photos.edit.Cut
import elea.android.ui.photos.edit.Lie
import elea.android.ui.photos.edit.PhotoParts
import elea.android.ui.photos.oneByOne
import elea.android.ui.photos.viewer.PREVIEW_SIDE
import elea.android.ui.photos.viewer.inFull
import elea.android.ui.photos.viewer.isReadable
import elea.core.ApiException
import elea.core.PhotoSize
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.max

/** Of a pixel. */
private const val BYTES = 4

/**
 * What a photo shows in more pixels than its preview has: parts of its file or, where Android reads none, all of it in as
 * many as there is memory for.
 */
internal sealed interface ShownFile : AutoCloseable {
    /**
     * What a pane shows by [cutOf] of a photo of that size, in at most so many pixels, or the [last] one that has it as
     * well. Null while the preview will do and when the file cannot be read.
     */
    suspend fun read(
        last: CloseUp?,
        most: Int,
        cutOf: (PhotoSize) -> Cut?,
    ): CloseUp?

    class InParts(
        private val size: PhotoSize,
        private val part: suspend (Cut) -> CloseUp?,
        private val onClose: () -> Unit = {},
    ) : ShownFile {
        override suspend fun read(
            last: CloseUp?,
            most: Int,
            cutOf: (PhotoSize) -> Cut?,
        ): CloseUp? {
            val cut = cutOf(size)?.within(most, size) ?: return null
            return last?.takeIf { it.cut.serves(cut) } ?: part(cut.grown(most, size))
        }

        override fun close() = onClose()
    }

    class Whole(
        image: Bitmap,
    ) : ShownFile {
        private val size = PhotoSize(image.width, image.height)
        private val closeUp = CloseUp(Cut(Rect(0f, 0f, 1f, 1f), every = 1), image, Lie.whole(image.width, image.height))

        override suspend fun read(
            last: CloseUp?,
            most: Int,
            cutOf: (PhotoSize) -> Cut?,
        ): CloseUp? = closeUp.takeIf { cutOf(size) != null }

        override fun close() = Unit
    }

    companion object {
        /**
         * The file with what the entry [key] shows, as in its [preview]: that of the phone, or else from the server, which
         * makes a JPEG of one that this phone cannot read. Null if there is none, as for an edit that the server has yet
         * to draw or a photo that only an album shows. Fails with an [ApiException] when the server does not
         * give it.
         */
        suspend fun open(
            context: Context,
            library: Library,
            key: Long,
            preview: Bitmap,
            most: Int,
        ): ShownFile? {
            suspend fun read(file: suspend () -> File?): ShownFile? =
                inParts(preview) { file()?.let { ParcelFileDescriptor.open(it, ParcelFileDescriptor.MODE_READ_ONLY) } }
                    ?: file()?.let { decodeWithin(ImageDecoder.createSource(it), most * BYTES) }?.let(::Whole)

            val asset = library.asset(key).first()
            val shown = asset?.shown?.takeUnless { asset.isRedrawn }
            val phone = PhoneImages(context, library.phone)
            if (shown?.isRaw != true) inParts(preview) { phone.pictureFile(key) }?.let { return it }
            // Of some RAWs a phone reads no more than the small picture in them.
            phone
                .picture(key, most * BYTES)
                ?.takeIf { shown?.isRaw != true || max(it.width, it.height) > PREVIEW_SIDE }
                ?.let { return Whole(it) }
            if (asset == null || shown == null) return null
            return asset.inFull(
                shown,
                read = { if (shown.isReadable) read { library.image(key, Rendition.ORIGINAL) } else null },
                make = { read { library.fullSize(key) } },
            )
        }

        private suspend fun inParts(
            preview: Bitmap,
            open: suspend () -> ParcelFileDescriptor?,
        ): ShownFile? =
            open()?.use { file ->
                if (typeOf(file) !in HELD_WHOLE) {
                    val parts = withContext(decoding) { PhotoParts.of(file, preview) } ?: return null
                    return InParts(parts.size, { withContext(decoding) { parts.read(it) } }, parts::close)
                }
                val size = withContext(oneByOne) { PhotoParts.of(file, preview)?.use { it.size } } ?: return null
                InParts(size, { cut ->
                    open()?.use { withContext(oneByOne) { PhotoParts.of(it, preview)?.use { it.read(cut) } } }
                })
            }

        private fun typeOf(file: ParcelFileDescriptor): String? {
            val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFileDescriptor(file.fileDescriptor, null, options)
            return options.outMimeType
        }
    }
}
