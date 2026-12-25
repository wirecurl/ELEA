import { useEffect, useRef } from 'react'

import { finish } from '@/lib/color/finish'
import { cut } from '@/lib/color/painter'
import { cropOf, type Draft, type Size } from '@/lib/photo-edit'

import { useGrain } from './use-grain'

/** The longer side of a preview from the server, which this is to look like. */
const MOST_PIXELS = 2048

/** A photo with its light and colour, as a new object each time it is drawn. */
export interface Developed {
  canvas: HTMLCanvasElement
}

/**
 * What the crop leaves of a photo with its vignette and grain, `shown` pixels of the page long at its longer side. How
 * far grain moves a pixel depends on what is there, so it cannot lie over the photo on its own.
 */
export function GrainLayer({
  photo,
  draft,
  size,
  shown,
}: {
  photo: Developed
  draft: Draft
  size: Size
  shown: number
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const crop = cropOf(draft, size)
  const side = Math.min(MOST_PIXELS, Math.max(1, Math.round(shown * window.devicePixelRatio)))
  const [width, height] = [crop.width, crop.height].map((length) =>
    Math.max(1, Math.round((length * side) / Math.max(crop.width, crop.height))),
  )
  const found = useGrain({ ...draft.adjustments.grain, width, height })
  // For a picture of another shape there is none for a moment.
  const moves = found?.shape.width === width && found.shape.height === height ? found.moves : undefined
  useEffect(() => {
    const part = cut(photo.canvas, draft, size, side)
    const picture = part?.getContext('2d')?.getImageData(0, 0, width, height)
    if (!picture || !canvas.current) return
    finish(picture, moves ? draft.adjustments : { vignette: draft.adjustments.vignette }, moves)
    canvas.current.width = width
    canvas.current.height = height
    canvas.current.getContext('2d')?.putImageData(picture, 0, 0)
  }, [photo, draft, size, side, width, height, moves])
  return <canvas ref={canvas} aria-hidden className="pointer-events-none absolute inset-0 size-full" />
}
