import { useState } from 'react'

import { shownResource } from '@/components/viewer/resource'
import { uneditedPreviewUrl } from '@/lib/api/endpoints'
import type { Asset } from '@/lib/api/schema.gen'
import { photoSize } from '@/lib/photo-edit'

import { usePreviewSource } from './use-preview-source'

/** What small pictures of a photo in its states are drawn from, once `loader`, which has to be on the page, has it. */
export function useUneditedSource(photo: Asset | undefined) {
  const [image, setImage] = useState<HTMLImageElement>()
  const file = photo && shownResource(photo)
  const size = image && photoSize(file, { width: image.naturalWidth, height: image.naturalHeight })
  return {
    source: usePreviewSource(photo?.id, image, size),
    loader: photo && (
      <img
        key={photo.id}
        src={uneditedPreviewUrl(photo.id, file?.id)}
        alt=""
        hidden
        onLoad={({ currentTarget }) => setImage(currentTarget)}
      />
    ),
  }
}
