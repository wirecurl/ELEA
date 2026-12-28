import { useQuery } from '@tanstack/react-query'
import { useEffect, useMemo, useState } from 'react'

import type { UneditedFile } from '@/components/viewer/resource'
import type { Load } from '@/components/zoom/resolution'
import type { CropArea, RetouchSpot } from '@/lib/api/schema.gen'
import { type Cut, cutFor, grown, serves, type Sight } from '@/lib/close-up'
import type { Piece } from '@/lib/color/painter'
import { readsHeic } from '@/lib/heic'
import { useMadePicture } from '@/lib/made-picture'
import type { Draft, Rect, Size } from '@/lib/photo-edit'
import { COLOURS, drawSpots, type Ground } from '@/lib/retouch/retouched'
import { NO_SPOTS } from '@/lib/retouch/spots'
import { DECODED } from '@/lib/zoom'

import { useFollowing } from './use-following'

/** How long an enlarged photo has to rest before more of its pixels are read. */
const REST_MS = 120
/** How much the shape of a file may differ from that of the photo by rounding. */
const CROOKED = 0.02
const HEIC = new Set(['image/heic', 'image/heif'])

/** What an editor shows of a photo beyond its preview. */
export interface CloseUp {
  /** What the last things were found for, some more than shows. */
  sight?: Sight
  /** The photo there in the pixels of its file. */
  piece?: Piece & { picture: HTMLCanvasElement }
  state: Load | 'unsupported'
}

/** The pixels of the photo in `file` that `sight` shows of what `crop` leaves, once that rests; without one, none. */
export function useCloseUp(
  file: UneditedFile | undefined,
  sight: Sight | undefined,
  crop: Rect | undefined,
  draft: Draft | undefined,
  size: Size | undefined,
  preview: Size | undefined,
): CloseUp {
  const held = useRested(sight, crop)
  const cut = held && draft && size && preview && cutFor(held, draft, size, preview)
  const { url, failed } = useReadable(file, cut !== undefined)
  const loaded = useFullSize(url)
  const full = failed ? 'failed' : loaded
  const image = full !== 'failed' && size && full && isAlike(full, size) ? full : undefined
  const wanted = cut && JSON.stringify(cut)
  const { piece, state } = usePiece(image, wanted, draft?.retouch ?? NO_SPOTS)
  if (!cut) return { sight: held, state: 'idle' }
  if (!file || (full && full !== 'failed' && !image)) return { sight: held, state: 'unsupported' }
  return { sight: held, piece, state: full === 'failed' ? full : state }
}

/** What a cut, as JSON, has of a photo with its spots; for as long as these are being drawn, what the last one had. */
function usePiece(
  image: HTMLImageElement | undefined,
  cut: string | undefined,
  spots: readonly RetouchSpot[],
): Pick<CloseUp, 'piece'> & { state: Load } {
  const hasSpots = spots.length > 0
  const bare = useMemo(
    () => (image && cut ? groundOf(image, JSON.parse(cut), hasSpots) : undefined),
    [image, cut, hasSpots],
  )
  const wanted = useMemo(() => (bare && hasSpots ? { ...bare, spots } : undefined), [bare, spots, hasSpots])
  const drawn = useFollowing(wanted, drawPiece)
  if (!bare) return { state: 'loading' }
  if (!wanted) return { piece: { picture: bare.ground.picture, area: bare.area }, state: 'loaded' }
  const { piece } = drawn?.result ?? {}
  const isDrawn = drawn !== undefined && drawn.wanted === wanted
  return { piece, state: !isDrawn ? 'loading' : drawn.result.failed ? 'failed' : 'loaded' }
}

/** A cut of a photo as its file has it. */
interface Bare {
  ground: Ground
  area: CropArea
}

interface WithSpots extends Bare {
  spots: readonly RetouchSpot[]
}

interface Drawn {
  piece: CloseUp['piece']
  /** Whether it is still the one before. */
  failed?: boolean
}

async function drawPiece(
  { ground, area, spots }: WithSpots,
  last: { wanted: WithSpots; result: Drawn } | undefined,
): Promise<Drawn> {
  const { piece, failed } = last?.result ?? {}
  const before =
    piece && !failed && last?.wanted.ground === ground
      ? { spots: last.wanted.spots, picture: piece.picture }
      : undefined
  try {
    return { piece: { picture: await drawSpots(ground, spots, before), area } }
  } catch {
    return { piece, failed: true }
  }
}

const isAlike = (image: HTMLImageElement, size: Size) =>
  Math.abs(image.naturalWidth / image.naturalHeight / (size.width / size.height) - 1) < CROOKED

/** What a photo that is moved and zoomed shows once it rests, which stays for as long as it will do. */
function useRested(sight: Sight | undefined, crop: Rect | undefined): Sight | undefined {
  const [held, setHeld] = useState<Sight>()
  if (!sight && held) setHeld(undefined)
  const wanted = sight && crop && JSON.stringify([sight, crop])
  useEffect(() => {
    if (!wanted) return
    const [shown, whole]: [Sight, Rect] = JSON.parse(wanted)
    if (held && serves(held, shown)) return
    const rest = setTimeout(() => setHeld(grown(shown, whole)), REST_MS)
    return () => clearTimeout(rest)
  }, [wanted, held])
  return held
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

/** Some pixels of a photo that would have those of `whole`. */
function read(image: HTMLImageElement, whole: Size, { left, top, width, height }: Rect, isForReading: boolean) {
  const picture = document.createElement('canvas')
  picture.width = width
  picture.height = height
  // It also shows as it is, with all the colours of the file.
  const context = picture.getContext('2d', { ...COLOURS, willReadFrequently: isForReading })
  if (!context) return undefined
  context.imageSmoothingQuality = 'high'
  const [across, down] = [image.naturalWidth / whole.width, image.naturalHeight / whole.height]
  context.drawImage(image, left * across, top * down, width * across, height * down, 0, 0, width, height)
  return context
}

function groundOf(image: HTMLImageElement, { whole, pixels, area }: Cut, isForReading: boolean): Bare | undefined {
  const context = read(image, whole, pixels, isForReading)
  const readBeyond = (beyond: Rect) => {
    const part = read(image, whole, beyond, true)
    if (!part) throw new Error('no canvas for the photo')
    return part.getImageData(0, 0, beyond.width, beyond.height)
  }
  return context && { ground: { size: whole, within: pixels, picture: context.canvas, readBeyond }, area }
}
