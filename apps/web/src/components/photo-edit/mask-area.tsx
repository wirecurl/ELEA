import { cn } from 'cn'
import { type CSSProperties, type Ref, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react'

import type { Mask } from '@/lib/api/schema.gen'
import { areaOf, type Narrowed } from '@/lib/color/area'
import { cellsOfMask, coverageSize } from '@/lib/color/coverage'
import { findMap, mapsOf, pictureIn } from '@/lib/color/painter'
import type { Rect, Size } from '@/lib/photo-edit'

/** Shows other cells than those of the mask, as they are while a stroke is drawn, where they changed. */
export type ShowCells = (cells: Uint8Array, changed: Rect) => void

/** Where a mask is on the photo in `image`, in the place `style` gives the photo. */
export function MaskArea({
  image,
  mask,
  hidden,
  style,
  ref,
}: {
  image: HTMLImageElement
  mask: Mask
  hidden: boolean
  style: CSSProperties
  ref?: Ref<ShowCells>
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const { gradient, circle, strokes, inverted, brightness: range } = mask
  const size = useMemo(() => ({ width: image.naturalWidth, height: image.naturalHeight }), [image])
  // Many strokes take a while, which the range must not wait for.
  const cells = useMemo(
    () => cellsOfMask({ gradient, circle, strokes, inverted }, size),
    [gradient, circle, strokes, inverted, size],
  )
  const narrows = range !== undefined
  const [map, setMap] = useState(mapsOf(image).brightness)
  const picture = useMemo(() => (narrows ? pictureIn(image, coverageSize(size)) : undefined), [image, narrows, size])
  const narrowed = useMemo(() => range && map && picture && { range, map, picture }, [range, map, picture])

  useEffect(() => {
    if (!narrows) return
    let current = true
    void findMap(image, 'brightness').then(() => current && setMap(mapsOf(image).brightness))
    return () => {
      current = false
    }
  }, [image, narrows])

  useEffect(() => {
    if (!canvas.current || (narrows && !narrowed)) return
    const whole = coverageSize(size)
    // Sizing it empties it, so both happen before the next frame.
    Object.assign(canvas.current, whole)
    draw(canvas.current, cells, whole, { left: 0, top: 0, ...whole }, narrowed)
  }, [cells, size, narrows, narrowed])

  useImperativeHandle(
    ref,
    () => (shown, changed) => {
      if (canvas.current) draw(canvas.current, shown, coverageSize(size), changed, narrowed)
    },
    [size, narrowed],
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

function draw(canvas: HTMLCanvasElement, cells: Uint8Array, whole: Size, part: Rect, narrowed?: Narrowed): void {
  const context = canvas.getContext('2d')
  const { left, top, width, height } = part
  if (!context || width === 0 || height === 0) return
  context.putImageData(areaOf(cells, whole, part, narrowed), left, top)
  context.save()
  context.beginPath()
  context.rect(left, top, width, height)
  context.clip()
  context.globalCompositeOperation = 'source-in'
  context.fillStyle = getComputedStyle(canvas).color
  context.fillRect(left, top, width, height)
  context.restore()
}
