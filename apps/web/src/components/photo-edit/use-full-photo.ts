import { useQuery } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import type { UneditedFile } from '@/components/viewer/resource'
import type { Load } from '@/components/zoom/resolution'
import { readsHeic } from '@/lib/heic'
import { useMadePicture } from '@/lib/made-picture'
import type { Size } from '@/lib/photo-edit'
import { DECODED } from '@/lib/zoom'

/** How much the shape of a file may differ from that of the photo by rounding. */
const CROOKED = 0.02
const HEIC = new Set(['image/heic', 'image/heif'])

/** A photo in all of its pixels, once these are there. */
export interface FullPhoto {
  image?: HTMLImageElement
  state: Load | 'unsupported'
}

const isAlike = (image: HTMLImageElement, size: Size) =>
  Math.abs(image.naturalWidth / image.naturalHeight / (size.width / size.height) - 1) < CROOKED

/** The photo in `file`, read from when it is `needed` on. */
export function useFullPhoto(file: UneditedFile | undefined, needed: boolean, size: Size | undefined): FullPhoto {
  const { url, failed } = useReadable(file, needed)
  const loaded = useFullSize(url)
  const full = failed ? 'failed' : loaded
  if (!needed) return { state: 'idle' }
  if (full === 'failed') return { state: full }
  if (!file || (full && size && !isAlike(full, size))) return { state: 'unsupported' }
  return full && size ? { image: full, state: 'loaded' } : { state: 'loading' }
}

/**
 * What the browser reads of a photo, from when it is `needed` on: its file, or the JPEG of the server once that is made.
 * The server makes one only for those who come close.
 */
function useReadable(file: UneditedFile | undefined, needed: boolean): { url?: string; failed?: boolean } {
  const isDecoded = file !== undefined && DECODED.has(file.mimeType)
  const isHeic = file !== undefined && HEIC.has(file.mimeType)
  const heic = useQuery({
    queryKey: ['reads-heic'],
    queryFn: readsHeic,
    enabled: needed && isHeic,
    staleTime: Infinity,
  })
  const reads = isDecoded || (isHeic && heic.data)
  const jpeg = needed && file && reads === false ? file.jpeg : undefined
  const made = useMadePicture(jpeg)
  if (needed && file && reads) return { url: file.url }
  return { url: made.isSuccess ? jpeg : undefined, failed: made.isError && !made.isFetching }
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
