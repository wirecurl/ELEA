import { useEffect, useMemo, useState } from 'react'

import type { Load } from '@/components/zoom/resolution'
import { type Cut, cutFor, grown, serves, type Sight } from '@/lib/close-up'
import type { Piece } from '@/lib/color/painter'
import type { Draft, Rect, Size } from '@/lib/photo-edit'

/** How long an enlarged photo has to rest before more of its pixels are read. */
const REST_MS = 120
/** How much the shape of a file may differ from that of the photo by rounding. */
const CROOKED = 0.02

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
  file: string | undefined,
  sight: Sight | undefined,
  crop: Rect | undefined,
  draft: Draft | undefined,
  size: Size | undefined,
  preview: Size | undefined,
): CloseUp {
  const held = useRested(sight, crop)
  const cut = held && draft && size && preview && cutFor(held, draft, size, preview)
  const full = useFullSize(file, cut !== undefined)
  const image = full !== 'failed' && size && full && isAlike(full, size) ? full : undefined
  const wanted = image && cut && JSON.stringify(cut)
  const piece = useMemo(() => (image && wanted ? read(image, JSON.parse(wanted)) : undefined), [image, wanted])
  if (!cut) return { sight: held, state: 'idle' }
  if (!file || (full && full !== 'failed' && !image)) return { sight: held, state: 'unsupported' }
  return { sight: held, piece, state: full === 'failed' ? full : full ? 'loaded' : 'loading' }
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

/** The photo in `file`, from when it is `needed` on; what failed is tried again when that is so another time. */
function useFullSize(file: string | undefined, needed: boolean): HTMLImageElement | 'failed' | undefined {
  const [full, setFull] = useState<HTMLImageElement | 'failed'>()
  const isThere = full !== undefined && full !== 'failed'
  useEffect(() => {
    if (!file || !needed || isThere) return
    const image = new Image()
    let ends = false
    const end = (result: HTMLImageElement | 'failed') => {
      if (ends) return
      ends = true
      setFull(result)
    }
    image.src = file
    // Some browsers do not decode a very large one ahead, but show it.
    image.decode().then(
      () => end(image),
      () => end(image.naturalWidth > 0 ? image : 'failed'),
    )
    return () => {
      if (!ends) image.src = ''
      ends = true
    }
  }, [file, needed, isThere])
  return full
}

function read(image: HTMLImageElement, { area, pixels: { width, height } }: Cut): CloseUp['piece'] {
  const picture = document.createElement('canvas')
  picture.width = width
  picture.height = height
  // It also shows as it is, with all the colours of the file.
  const context = picture.getContext('2d', { colorSpace: 'display-p3' })
  if (!context) return undefined
  context.imageSmoothingQuality = 'high'
  const { naturalWidth: across, naturalHeight: down } = image
  context.drawImage(
    image,
    area.left * across,
    area.top * down,
    area.width * across,
    area.height * down,
    0,
    0,
    width,
    height,
  )
  return { picture, area }
}
