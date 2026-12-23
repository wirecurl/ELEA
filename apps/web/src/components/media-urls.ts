import { createContext, useContext } from 'react'

import { previewUrl, thumbnailUrl, videoUrl } from '@/lib/api/endpoints'

/** Where the images and videos of assets come from: the signed-in user's API, a shared album or an album link. */
export interface MediaUrls {
  /** `version` is the asset's thumbhash, which is new with every picture. */
  thumbnail: (id: string, version?: string | null) => string
  preview: (id: string, version?: string | null) => string
  video: (id: string, codecs: readonly string[]) => string
}

export const MediaUrlsContext = createContext<MediaUrls>({
  thumbnail: thumbnailUrl,
  preview: previewUrl,
  video: videoUrl,
})

export const useMediaUrls = () => useContext(MediaUrlsContext)
