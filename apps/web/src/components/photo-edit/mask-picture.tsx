import { useEffect, useRef } from 'react'

import type { Mask, PhotoEdit } from '@/lib/api/schema.gen'
import { cellsOfMask, coverageSize } from '@/lib/color/coverage'
import { cut } from '@/lib/color/painter'
import { type Draft, type Size, settingsOf, draftOf } from '@/lib/photo-edit'

/** The pixels of the longer side: sharp at the size of an entry in a list. */
const SIDE = 96

/** A small picture of a mask, white where it is, as the photo lies and is cropped. */
export function MaskPicture({ mask, draft, size }: { mask: Mask; draft: Draft; size: Size }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const { crop, mirrored, quarterTurns, straighten, perspective } = settingsOf(draft, size)
  const key = JSON.stringify([mask, { crop, mirrored, quarterTurns, straighten, perspective }, size])

  useEffect(() => {
    const [shown, lying, whole]: [Mask, PhotoEdit, Size] = JSON.parse(key)
    const scale = Math.min(1, SIDE / Math.max(whole.width, whole.height))
    const photo = { width: Math.ceil(whole.width * scale), height: Math.ceil(whole.height * scale) }
    const cells = cellsOfMask(shown, photo)
    const { width, height } = coverageSize(photo)
    const source = document.createElement('canvas')
    source.width = width
    source.height = height
    const pixels = new ImageData(width, height)
    for (let cell = 0; cell < cells.length; cell += 1) pixels.data.fill(cells[cell], 4 * cell, 4 * cell + 3)
    for (let at = 3; at < pixels.data.length; at += 4) pixels.data[at] = 255
    source.getContext('2d')?.putImageData(pixels, 0, 0)
    const drawn = cut(source, draftOf(lying, whole), whole, SIDE)
    if (!canvas.current || !drawn) return
    canvas.current.width = drawn.width
    canvas.current.height = drawn.height
    canvas.current.getContext('2d')?.drawImage(drawn, 0, 0)
  }, [key])

  return <canvas ref={canvas} aria-hidden className="h-8 w-11 shrink-0 rounded-md bg-black object-cover" />
}
