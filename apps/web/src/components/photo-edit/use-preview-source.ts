import { useMemo } from 'react'

import { shrunk } from '@/lib/color/painter'
import type { Size } from '@/lib/photo-edit'

/** How many pixels of a photo its previews are drawn from. */
const PREVIEW_PIXELS = 300_000

/** What previews of a photo are drawn from: a small copy of its file, and the size of the file. */
export interface PreviewSource {
  picture: HTMLCanvasElement
  size: Size
}

export function usePreviewSource(
  image: HTMLImageElement | undefined,
  size: Size | undefined,
): PreviewSource | undefined {
  const { width, height } = size ?? {}
  return useMemo(
    () => (image && width && height ? { picture: shrunk(image, PREVIEW_PIXELS), size: { width, height } } : undefined),
    [image, width, height],
  )
}
