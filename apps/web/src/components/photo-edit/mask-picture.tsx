import { cn } from 'cn'
import { useEffect, useRef, useState } from 'react'

import type { Mask, PhotoEdit } from '@/lib/api/schema.gen'
import { cellsShown, coverageSize, subjectOf } from '@/lib/color/coverage'
import { cut } from '@/lib/color/painter'
import { type Subject, subjectIn } from '@/lib/color/subject'
import { type Draft, type Size, settingsOf, draftOf } from '@/lib/photo-edit'
import { loadSubject } from '@/lib/subjects'

/** The pixels of the longer side: sharp at the size of an entry in a list. */
const SIDE = 96

/** A small picture of a mask, white where it is, as the photo lies and is cropped. */
export function MaskPicture({ assetId, mask, draft, size }: { assetId: string; mask: Mask; draft: Draft; size: Size }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const { crop, mirrored, quarterTurns, straighten, perspective } = settingsOf(draft, size)
  const key = JSON.stringify([mask, { crop, mirrored, quarterTurns, straighten, perspective }, size])

  const map = subjectOf(mask)
  const [found, setFound] = useState<{ map: string; subject: Subject }>()
  const subject = found?.map === map ? found?.subject : undefined
  useEffect(() => {
    if (map === undefined) return
    let isWanted = true
    loadSubject(assetId, map).then(
      (subject) => isWanted && setFound({ map, subject }),
      // The photo says that it is missing.
      () => undefined,
    )
    return () => {
      isWanted = false
    }
  }, [assetId, map])
  const isThere = map === undefined || subject !== undefined

  useEffect(() => {
    if (!isThere) return
    const [shown, lying, whole]: [Mask, PhotoEdit, Size] = JSON.parse(key)
    const scale = Math.min(1, SIDE / Math.max(whole.width, whole.height))
    const photo = { width: Math.ceil(whole.width * scale), height: Math.ceil(whole.height * scale) }
    const { width, height } = coverageSize(photo)
    const parts = subject && Uint8Array.from(subjectIn(subject, { width, height }), (part) => 255 * part + 0.5)
    const cells = cellsShown(shown, photo, parts)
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
  }, [key, isThere, subject])

  return (
    <canvas
      ref={canvas}
      aria-hidden
      className={cn('h-8 w-11 shrink-0 rounded-md object-cover', isThere ? 'bg-black' : 'bg-muted')}
    />
  )
}
