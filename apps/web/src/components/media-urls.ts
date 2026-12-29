import { createContext, useContext, useMemo } from 'react'

import { previewUrl, thumbnailUrl, type VideoExtent, type VideoQuality, videoUrl } from '@/lib/api/endpoints'
import { useDrawnEdit, useDrawnEdits } from '@/lib/drawn-edits'
import { browserCodecs, type VideoSources } from '@/lib/video'

/** Where the images and videos of assets come from: the signed-in user's API, a shared album or an album link. */
export interface MediaUrls {
  /** `version` is the asset's thumbhash, which is new with every picture. */
  thumbnail: (id: string, version?: string | null) => string
  preview: (id: string, version?: string | null) => string
  video: (id: string, codecs: readonly string[], extent: VideoExtent, quality?: VideoQuality) => string
}

export const MediaUrlsContext = createContext<MediaUrls>({
  thumbnail: thumbnailUrl,
  preview: previewUrl,
  video: videoUrl,
})

/** The addresses of what assets show, which for an edit just made is the picture this browser has drawn of it. */
export function useMediaUrls(): MediaUrls {
  const urls = useContext(MediaUrlsContext)
  const drawn = useDrawnEdits()
  return useMemo(
    () => ({
      ...urls,
      thumbnail: (id, version) => drawn.get(id)?.url ?? urls.thumbnail(id, version),
      preview: (id, version) => drawn.get(id)?.url ?? urls.preview(id, version),
    }),
    [urls, drawn],
  )
}

/** The addresses of an asset's video for this browser. */
export const videoSources = (urls: MediaUrls, id: string, extent: VideoExtent): VideoSources => ({
  light: urls.video(id, browserCodecs(), extent, 'light'),
  best: urls.video(id, browserCodecs(), extent),
})

/** The same for a single thumbnail, of which a grid has a thousand: the edits of others do not matter to it. */
export function useThumbnailUrl(id: string, version: string | null | undefined): string {
  const urls = useContext(MediaUrlsContext)
  return useDrawnEdit(id)?.url ?? urls.thumbnail(id, version)
}
