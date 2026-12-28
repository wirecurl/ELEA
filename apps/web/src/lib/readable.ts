import { useQuery } from '@tanstack/react-query'

import { readsHeic } from './heic'
import { useMadePicture } from './made-picture'
import { DECODED } from './zoom'

const HEIC = new Set(['image/heic', 'image/heif'])

/** The file of a photo, which not every browser can read. */
export interface PhotoFile {
  mimeType: string
  url: string
  /** A JPEG of it, which the server makes for browsers that cannot read the file. */
  jpeg?: string
}

/**
 * What the browser reads of a photo, from when it is `needed` on: its file, or the JPEG of the server once that is made.
 * The server makes one only for those who come close.
 */
export function useReadable(file: PhotoFile | undefined, needed: boolean): { url?: string; failed?: boolean } {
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
