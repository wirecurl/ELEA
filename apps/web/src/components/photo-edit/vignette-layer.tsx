import { type CSSProperties, useEffect, useRef } from 'react'

import type { Vignette } from '@/lib/api/schema.gen'
import { vignetteOver } from '@/lib/color/vignette'

/** The pixels of the longer side of the layer: it is smooth enough to be stretched. */
const SIDE = 512

/** The vignette over what the crop leaves of a photo, whose width is `ratio` times its height. */
export function VignetteLayer({ vignette, ratio, style }: { vignette: Vignette; ratio: number; style: CSSProperties }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const width = Math.max(1, Math.round(SIDE * Math.min(1, ratio)))
  const height = Math.max(1, Math.round(SIDE / Math.max(1, ratio)))
  useEffect(() => {
    if (!canvas.current) return
    // Sizing it empties it, so both happen before the next frame.
    canvas.current.width = width
    canvas.current.height = height
    canvas.current.getContext('2d')?.putImageData(vignetteOver(vignette, width, height), 0, 0)
  }, [vignette, width, height])
  return <canvas ref={canvas} aria-hidden className="pointer-events-none absolute" style={style} />
}
