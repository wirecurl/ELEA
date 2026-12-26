import { type CSSProperties, useEffect, useMemo, useRef, useState } from 'react'

import type { Mask } from '@/lib/api/schema.gen'
import { areaOf } from '@/lib/color/area'
import { cellsOfMask, coverageSize } from '@/lib/color/coverage'
import { findMap, mapsOf, pictureIn } from '@/lib/color/painter'

/** Where a mask is on the photo in `image`, in the place `style` gives the photo. */
export function MaskArea({ image, mask, style }: { image: HTMLImageElement; mask: Mask; style: CSSProperties }) {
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

  useEffect(() => {
    if (!narrows) return
    let current = true
    void findMap(image, 'brightness').then(() => current && setMap(mapsOf(image).brightness))
    return () => {
      current = false
    }
  }, [image, narrows])

  useEffect(() => {
    const context = canvas.current?.getContext('2d')
    const narrowed = range && map && picture && { range, map, picture }
    if (!canvas.current || !context || (range && !narrowed)) return
    const area = areaOf(cells, coverageSize(size), narrowed)
    canvas.current.width = area.width
    canvas.current.height = area.height
    context.putImageData(area, 0, 0)
    context.globalCompositeOperation = 'source-in'
    context.fillStyle = getComputedStyle(canvas.current).color
    context.fillRect(0, 0, area.width, area.height)
  }, [cells, size, range, map, picture])

  return (
    <canvas
      ref={canvas}
      aria-hidden
      className="pointer-events-none absolute top-0 left-0 origin-top-left text-mask"
      style={style}
    />
  )
}
