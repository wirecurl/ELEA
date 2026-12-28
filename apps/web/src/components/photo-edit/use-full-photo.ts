import { useEffect, useState } from 'react'

import type { Load } from '@/components/zoom/resolution'
import type { Size } from '@/lib/photo-edit'
import { type PhotoFile, useReadable } from '@/lib/readable'

/** How much the shape of a file may differ from that of the photo by rounding. */
const CROOKED = 0.02

/** A photo in all of its pixels, once these are there. */
export interface FullPhoto {
  image?: HTMLImageElement
  state: Load | 'unsupported'
}

const isAlike = (image: HTMLImageElement, size: Size) =>
  Math.abs(image.naturalWidth / image.naturalHeight / (size.width / size.height) - 1) < CROOKED

/** The photo in `file`, read from when it is `needed` on. */
export function useFullPhoto(file: PhotoFile | undefined, needed: boolean, size: Size | undefined): FullPhoto {
  const { url, failed } = useReadable(file, needed)
  const loaded = useFullSize(url)
  const full = failed ? 'failed' : loaded
  if (!needed) return { state: 'idle' }
  if (full === 'failed') return { state: full }
  if (!file || (full && size && !isAlike(full, size))) return { state: 'unsupported' }
  return full && size ? { image: full, state: 'loaded' } : { state: 'loading' }
}

/** The photo at `url`, once there is one; what failed is tried again when that is so another time. */
function useFullSize(url: string | undefined): HTMLImageElement | 'failed' | undefined {
  const [full, setFull] = useState<HTMLImageElement | 'failed'>()
  const isThere = full !== undefined && full !== 'failed'
  useEffect(() => {
    if (!url || isThere) return
    const image = new Image()
    let ends = false
    const end = (result: HTMLImageElement | 'failed') => {
      if (ends) return
      ends = true
      setFull(result)
    }
    image.src = url
    // Some browsers do not decode a very large one ahead, but show it.
    image.decode().then(
      () => end(image),
      () => end(image.naturalWidth > 0 ? image : 'failed'),
    )
    return () => {
      if (!ends) image.src = ''
      ends = true
    }
  }, [url, isThere])
  return full
}
