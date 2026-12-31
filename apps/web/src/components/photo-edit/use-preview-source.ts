import { useMemo } from 'react'

import { shrunk } from '@/lib/color/painter'
import type { Size } from '@/lib/photo-edit'
import type { SensorLight } from '@/lib/relight/light'

/** How many pixels of a photo its previews are drawn from. */
const PREVIEW_PIXELS = 300_000

/** What previews of a photo are drawn from: a small copy of its file, and the size of the file. */
export interface PreviewSource {
  assetId: string
  picture: HTMLCanvasElement
  size: Size
  /** That behind the photo, once it is there. */
  light?: SensorLight
}

export function usePreviewSource(
  assetId: string | undefined,
  image: HTMLImageElement | undefined,
  size: Size | undefined,
  light?: SensorLight,
): PreviewSource | undefined {
  const { width, height } = size ?? {}
  const picture = useMemo(() => image && shrunk(image, PREVIEW_PIXELS), [image])
  const small = useMemo(() => light && { ...light, picture: shrunk(light.picture, PREVIEW_PIXELS) }, [light])
  return useMemo(
    () =>
      assetId && picture && width && height ? { assetId, picture, size: { width, height }, light: small } : undefined,
    [assetId, picture, width, height, small],
  )
}
