package elea.android.ui.photos.viewer

import elea.store.Library
import elea.store.PhoneFile
import elea.store.VideoCodec
import elea.store.VideoFile
import okhttp3.Call

/** Where a player gets a video from. Two of the same video are equal. */
internal interface VideoSource {
    /** What sends its requests to the server. */
    val calls: Call.Factory

    /** The phone's own file with it; null without one. */
    suspend fun own(): PhoneFile?

    /** What the server has for a phone that decodes these [codecs], unless the [original] is wanted its light version. */
    suspend fun served(
        codecs: Set<VideoCodec>,
        original: Boolean,
    ): VideoFile?

    /** Whether the player has the light version of [video] and could play its original as well. */
    suspend fun standsInForOriginal(video: VideoFile): Boolean
}

/** The video of the photo or video with this [key]. */
internal data class LibraryVideo(
    private val library: Library,
    private val key: Long,
) : VideoSource {
    override val calls: Call.Factory get() = library.calls

    override suspend fun own() = library.phone.video(key)

    override suspend fun served(
        codecs: Set<VideoCodec>,
        original: Boolean,
    ) = library.video(key, codecs, original)

    override suspend fun standsInForOriginal(video: VideoFile) = library.standsInForOriginal(video)
}
