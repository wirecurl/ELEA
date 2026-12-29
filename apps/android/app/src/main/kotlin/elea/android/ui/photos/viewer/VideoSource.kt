package elea.android.ui.photos.viewer

import elea.store.Library
import elea.store.PhoneFile
import elea.store.VideoCodec
import elea.store.VideoExtent
import elea.store.VideoFile
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flowOf
import okhttp3.Call

/** Where a player gets a video from. Two of the same video are equal. */
internal interface VideoSource {
    /** What sends its requests to the server. */
    val calls: Call.Factory

    /** What of the video shows, now and later. */
    val extents: Flow<VideoExtent>

    /** The phone's own file with it; null without one. */
    suspend fun own(): PhoneFile?

    /**
     * What the server has of the [extent] for a phone that decodes these [codecs], unless the [original] is wanted its
     * light version.
     */
    suspend fun served(
        codecs: Set<VideoCodec>,
        original: Boolean,
        extent: VideoExtent,
    ): VideoFile?

    /** Whether the player has the light version of [video] and could play its original as well. */
    suspend fun standsInForOriginal(video: VideoFile): Boolean
}

/** The video of the photo or video with this [key], of a trimmed one the part that shows unless [isWhole]. */
internal data class LibraryVideo(
    private val library: Library,
    private val key: Long,
    private val isWhole: Boolean = false,
) : VideoSource {
    override val calls: Call.Factory get() = library.calls

    override val extents: Flow<VideoExtent> get() = if (isWhole) flowOf(VideoExtent.WHOLE) else library.extent(key)

    override suspend fun own() = library.phone.video(key)

    override suspend fun served(
        codecs: Set<VideoCodec>,
        original: Boolean,
        extent: VideoExtent,
    ) = library.video(key, codecs, original, extent)

    override suspend fun standsInForOriginal(video: VideoFile) = library.standsInForOriginal(video)
}
