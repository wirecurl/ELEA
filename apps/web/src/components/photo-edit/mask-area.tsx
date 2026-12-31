import { cn } from 'cn'
import { type CSSProperties, type Ref, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react'

import type { Mask } from '@/lib/api/schema.gen'
import { areaOf, type Left, leftByBrightness, leftByTint, tintsIn } from '@/lib/color/area'
import { cellsShown, coverageSize } from '@/lib/color/coverage'
import { findMap, mapsOf, pictureIn, sizeOf, type Source } from '@/lib/color/painter'
import type { MapKind, PhotoMaps } from '@/lib/color/photo-maps'
import type { SubjectMap } from '@/lib/color/subject'
import type { Rect, Size } from '@/lib/photo-edit'

/** Shows other cells than those of the mask, as they are while a stroke is drawn, where they changed. */
export type ShowCells = (cells: Uint8Array, changed: Rect) => void

/** Where a mask is on the photo in `image`, in the place `style` gives the photo. */
export function MaskArea({
  image,
  mask,
  subject,
  hidden,
  style,
  ref,
}: {
  image: Source
  mask: Mask
  /** Where the subject of the mask is in that, if it is of one. */
  subject: SubjectMap | undefined
  hidden: boolean
  style: CSSProperties
  ref?: Ref<ShowCells>
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const { gradient, circle, subject: named, strokes, inverted, parts, brightness, color } = mask
  const size = useMemo(() => sizeOf(image), [image])
  // Many strokes take a while, which the range must not wait for.
  const cells = useMemo(
    () => cellsShown({ gradient, circle, subject: named, strokes, inverted, parts }, size, subject?.parts),
    [gradient, circle, named, strokes, inverted, parts, size, subject],
  )
  const brightnessMap = useMap(image, 'brightness', brightness !== undefined)
  const tintMap = useMap(image, 'tints', color !== undefined)
  const narrows = brightness !== undefined || color !== undefined
  const picture = useMemo(() => (narrows ? pictureIn(image, coverageSize(size)) : undefined), [image, narrows, size])
  // The colour of every cell takes a while, too, and a tolerance changes with every move.
  const tints = useMemo(() => tintMap && picture && tintsIn(tintMap, picture), [tintMap, picture])
  /** Nothing until all that a range is judged by is there. */
  const ranges = useMemo(() => {
    if ((brightness && !(brightnessMap && picture)) || (color && !tints)) return undefined
    return [
      ...(brightness && brightnessMap && picture ? [leftByBrightness(brightness, brightnessMap, picture)] : []),
      ...(color && tints ? [leftByTint(color, tints)] : []),
    ]
  }, [brightness, brightnessMap, picture, color, tints])

  useEffect(() => {
    if (!canvas.current || !ranges) return
    const whole = coverageSize(size)
    // Sizing it empties it, so both happen before the next frame.
    Object.assign(canvas.current, whole)
    draw(canvas.current, cells, whole, { left: 0, top: 0, ...whole }, ranges)
  }, [cells, size, ranges])

  useImperativeHandle(
    ref,
    () => (shown, changed) => {
      if (canvas.current) draw(canvas.current, shown, coverageSize(size), changed, ranges)
    },
    [size, ranges],
  )

  return (
    <canvas
      ref={canvas}
      aria-hidden
      className={cn('pointer-events-none absolute top-0 left-0 origin-top-left text-mask', hidden && 'invisible')}
      style={style}
    />
  )
}

/** A map of the photo once it is there, if it `isNeeded`. */
function useMap<Kind extends MapKind>(image: Source, kind: Kind, isNeeded: boolean): PhotoMaps[Kind] | undefined {
  const [map, setMap] = useState<PhotoMaps[Kind] | undefined>(mapsOf(image)[kind])
  useEffect(() => {
    if (!isNeeded) return
    let current = true
    void findMap(image, kind).then(() => current && setMap(mapsOf(image)[kind]))
    return () => {
      current = false
    }
  }, [image, kind, isNeeded])
  return isNeeded ? map : undefined
}

function draw(canvas: HTMLCanvasElement, cells: Uint8Array, whole: Size, part: Rect, ranges?: readonly Left[]): void {
  const context = canvas.getContext('2d')
  const { left, top, width, height } = part
  if (!context || width === 0 || height === 0) return
  context.putImageData(areaOf(cells, whole, part, ranges), left, top)
  context.save()
  context.beginPath()
  context.rect(left, top, width, height)
  context.clip()
  context.globalCompositeOperation = 'source-in'
  context.fillStyle = getComputedStyle(canvas).color
  context.fillRect(left, top, width, height)
  context.restore()
}
