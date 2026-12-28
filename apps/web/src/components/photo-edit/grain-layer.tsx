import { useEffect, useRef } from 'react'

import type { PhotoEdit } from '@/lib/api/schema.gen'
import type { Sight } from '@/lib/close-up'
import { finish } from '@/lib/color/finish'
import type { Values } from '@/lib/color/grid'
import { cutOut, type Piece } from '@/lib/color/painter'
import { cropOf, type Draft, type Rect, sameShape, settingsOf, type Size } from '@/lib/photo-edit'

import { useGrain } from './use-grain'

/** The longer side of a preview from the server, which this is to look like. */
const MOST_PIXELS = 2048

/** What was cut out of a photo. With a perspective that takes longer than anything else here. */
interface Part {
  photo: Piece
  edit: PhotoEdit
  rect: Rect
  canvas: HTMLCanvasElement | undefined
  /** The vignette and grain it was shown with last. */
  finishing?: string
  moves?: Values | undefined
}

const sameRect = (a: Rect, b: Rect) =>
  a.left === b.left && a.top === b.top && a.width === b.width && a.height === b.height

/**
 * A sight of what the crop leaves of a photo with its vignette and grain, over all of what the crop leaves. How far grain
 * moves a pixel depends on what is there, so it cannot lie over the photo on its own.
 */
export function GrainLayer({
  photo,
  draft,
  size,
  sight,
}: {
  /** With its light and colour, a new object each time it is drawn. */
  photo: Piece
  draft: Draft
  size: Size
  sight: Sight
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const last = useRef<Part>(undefined)
  const crop = cropOf(draft, size)
  const long = Math.max(sight.rect.width, sight.rect.height)
  const side = Math.min(MOST_PIXELS, Math.max(1, Math.round(long * sight.scale)))
  const scale = side / long
  const pixels = (length: number) => Math.max(1, Math.round(length * scale))
  const [width, height] = [pixels(sight.rect.width), pixels(sight.rect.height)]
  const left = Math.round((sight.rect.left - crop.left) * scale)
  const top = Math.round((sight.rect.top - crop.top) * scale)
  const [across, down] = [pixels(crop.width), pixels(crop.height)]
  const { size: grain, roughness } = draft.adjustments.grain ?? {}
  const moves = useGrain({
    size: grain,
    roughness,
    width,
    height,
    whole: { left, top, width: across, height: down },
  })
  useEffect(() => {
    const edit = settingsOf(draft, size)
    const isSame = last.current !== undefined && sameShape(last.current.edit, edit)
    // Until the grain of another part or size is found the last picture stays, stretched to where it belongs.
    if (!canvas.current || (!moves && isSame)) return
    const { left: x, top: y } = cropOf(draft, size)
    const rect = { left: x + left / scale, top: y + top / scale, width: width / scale, height: height / scale }
    if (!isSame || last.current?.photo !== photo || !sameRect(last.current.rect, rect)) {
      last.current = { photo, edit, rect, canvas: cutOut(photo, draft, size, rect, Math.max(width, height)) }
    }
    const { vignette, grain: wanted } = draft.adjustments
    const finishing = JSON.stringify([vignette, wanted])
    // Most of what changes in a draft shows in the photo, if at all.
    if (last.current.finishing === finishing && last.current.moves === moves) return
    Object.assign(last.current, { finishing, moves })
    const picture = last.current.canvas?.getContext('2d')?.getImageData(0, 0, width, height)
    if (!picture) return
    finish(picture, moves ? draft.adjustments : { vignette }, moves, { left, top, width: across, height: down })
    canvas.current.width = width
    canvas.current.height = height
    canvas.current.getContext('2d')?.putImageData(picture, 0, 0)
    const percent = (part: number) => `${100 * part}%`
    Object.assign(canvas.current.style, {
      left: percent(left / across),
      top: percent(top / down),
      width: percent(width / across),
      height: percent(height / down),
    })
  }, [photo, draft, size, scale, left, top, width, height, across, down, moves])
  return <canvas ref={canvas} aria-hidden className="pointer-events-none absolute" />
}
