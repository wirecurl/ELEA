import { createContext, useContext } from 'react'

import { previewUrl, thumbnailUrl, videoUrl } from '@/lib/api/endpoints'

/** Where the images and videos of assets come from: the signed-in user's API, or an album link's. */
export interface MediaUrls {
  thumbnail: (id: string) => string
  preview: (id: string) => string
  video: (id: string, codecs: readonly string[]) => string
}

export const MediaUrlsContext = createContext<MediaUrls>({
  thumbnail: thumbnailUrl,
  preview: previewUrl,
  video: videoUrl,
})

export const useMediaUrls = () => useContext(MediaUrlsContext)
