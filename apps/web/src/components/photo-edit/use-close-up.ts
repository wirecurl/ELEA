import { useEffect, useMemo, useState } from 'react'

import type { Load } from '@/components/zoom/resolution'
import { detailOf } from '@/lib/adjustments'
import type { RedEye, RetouchSpot } from '@/lib/api/schema.gen'
import { type Cut, cutFor, grown, partOf, serves, type Sight } from '@/lib/close-up'
import type { Piece } from '@/lib/color/painter'
import type { Space } from '@/lib/color/space'
import { readFor } from '@/lib/detail/area'
import { drawDetailed } from '@/lib/detail/detailed'
import type { Amounts } from '@/lib/detail/module'
import type { Draft, Rect, Size } from '@/lib/photo-edit'
import { NO_EYES } from '@/lib/retouch/eyes'
import { COLOURS, type Drawn, drawRetouch, type Ground } from '@/lib/retouch/retouched'
import { NO_SPOTS } from '@/lib/retouch/spots'

import { useFollowing } from './use-following'
import type { FullPhoto } from './use-full-photo'

/** How long an enlarged photo has to rest before more of its pixels are read. */
const REST_MS = 120

type Picture = Piece & { picture: HTMLCanvasElement }

/** What an editor shows of a photo beyond its preview. */
export interface CloseUp {
  /** The photo there in the pixels of its file, retouched, less noise and sharper. */
  piece?: Picture
  /** The same with nothing but its spots and eyes. */
  healed?: Picture
  state: Load | 'unsupported'
}

/**
 * What to read of a photo that shows `sight` of what `crop` leaves, once that rests; nothing without one or while its
 * preview will do. `sight` is what the last things were found for, some more than shows.
 */
export function useCut(
  sight: Sight | undefined,
  crop: Rect | undefined,
  draft: Draft | undefined,
  size: Size | undefined,
  preview: Size | undefined,
): { sight?: Sight; cut?: Cut } {
  const held = useRested(sight, crop)
  return { sight: held, cut: held && draft && size && preview && cutFor(held, draft, size, preview) }
}

/**
 * What a cut has of a photo with the spots, the eyes and the detail of the draft. While these are drawn, what the last
 * one had. `space` is the one the photo is drawn in.
 */
export function useCloseUp(
  photo: FullPhoto,
  cut: Cut | undefined,
  draft: Draft | undefined,
  size: Size | undefined,
  space: Space,
): CloseUp {
  const { image } = photo
  const [spots, eyes] = [draft?.retouch ?? NO_SPOTS, draft?.eyes ?? NO_EYES]
  const amounts = JSON.stringify(detailOf(draft?.adjustments ?? {}))
  const wantedCut = JSON.stringify(cut)
  const width = size?.width
  const hasDetail = amounts !== undefined
  const isDrawn = spots.length > 0 || eyes.length > 0 || hasDetail
  const bare = useMemo(
    () =>
      image && wantedCut && width
        ? groundOf(image, JSON.parse(wantedCut), width, space, isDrawn, hasDetail)
        : undefined,
    [image, wantedCut, width, space, isDrawn, hasDetail],
  )
  const wanted = useMemo<Wanted | undefined>(
    () => (bare && isDrawn ? { ...bare, spots, eyes, amounts: amounts && JSON.parse(amounts) } : undefined),
    [bare, isDrawn, spots, eyes, amounts],
  )
  const drawn = useFollowing(wanted, drawPiece)
  if (!cut) return { state: 'idle' }
  if (!bare) return { state: photo.state === 'loaded' ? 'failed' : photo.state }
  if (!wanted) {
    const piece = { picture: bare.ground.picture, area: bare.area }
    return { piece, healed: piece, state: 'loaded' }
  }
  const { piece, healed, failed } = drawn?.result ?? {}
  // That amounts are followed goes without saying.
  const isThere = drawn?.wanted.ground === wanted.ground && drawn.wanted.spots === spots && drawn.wanted.eyes === eyes
  return {
    piece,
    healed,
    state: !isThere ? 'loading' : failed ? 'failed' : 'loaded',
  }
}

/** A cut of a photo as its file has it, with what is around it if drawing that takes it. */
interface Bare {
  ground: Ground
  area: Piece['area']
  cut: Cut
  /** How large the photo is there beside its file. */
  scale: number
}

interface Wanted extends Bare {
  spots: readonly RetouchSpot[]
  eyes: readonly RedEye[]
  amounts: Amounts | undefined
}

interface Result {
  piece?: Picture
  healed?: Drawn & Picture & { eyes: readonly RedEye[] }
  /** Whether it is still the one before. */
  failed?: boolean
}

async function drawPiece(
  { ground, area, cut, scale, spots, eyes, amounts }: Wanted,
  last: { wanted: Wanted; result: Result } | undefined,
): Promise<Result> {
  const before = last?.wanted.ground === ground && !last.result.failed ? last.result.healed : undefined
  try {
    const isHealed = before?.spots === spots && before.eyes === eyes
    const healed = isHealed ? before : { ...(await drawRetouch(ground, { retouch: spots, eyes }, before)), eyes, area }
    if (!amounts) return { piece: healed, healed }
    const { pixels } = cut
    const within = { ...pixels, left: pixels.left - ground.within.left, top: pixels.top - ground.within.top }
    return { piece: { picture: await drawDetailed(healed.picture, within, amounts, scale), area: cut.area }, healed }
  } catch {
    return { ...last?.result, failed: true }
  }
}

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

/** `fileWidth` is how many pixels wide the photo is in its file. `hasMore` tells whether drawing takes what is around the cut. */
function groundOf(
  image: HTMLImageElement,
  cut: Cut,
  fileWidth: number,
  space: Space,
  isForReading: boolean,
  hasMore: boolean,
): Bare | undefined {
  const { whole, pixels } = cut
  const [left, width] = readFor(pixels.left, pixels.width, whole.width)
  const [top, height] = readFor(pixels.top, pixels.height, whole.height)
  const within = hasMore ? { left, top, width, height } : pixels
  const context = read(image, whole, within, isForReading)
  const readBeyond = (beyond: Rect) => {
    const part = read(image, whole, beyond, true)
    if (!part) throw new Error('no canvas for the photo')
    return part.getImageData(0, 0, beyond.width, beyond.height)
  }
  if (!context) return undefined
  const ground = { size: whole, within, space, settings: COLOURS, picture: context.canvas, readBeyond }
  return { ground, area: partOf(whole, within), cut, scale: whole.width / fileWidth }
}
