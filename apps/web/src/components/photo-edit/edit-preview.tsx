import { cn } from 'cn'
import { useEffect, useRef, useState } from 'react'

import { isNeutral } from '@/lib/adjustments'
import type { PhotoEdit } from '@/lib/api/schema.gen'
import { needsDetail } from '@/lib/color/local'
import { SMALL_LUT_SIZE } from '@/lib/color/lut'
import { requestLut } from '@/lib/color/luts'
import { findDetail, paintCut } from '@/lib/color/painter'
import { draftOf } from '@/lib/photo-edit'

import type { PreviewSource } from './use-preview-source'

/** The pixels of the longer side of a preview: sharp at the size of a tile. */
const TILE_SIDE = 224
/** How long a preview has to stay in sight to be drawn, so that a long list can be scrolled past. */
const GLANCE_MS = 80

/** A small picture of the photo with an edit, drawn once it is in sight. */
export function EditPreview({
  source,
  edit,
  side = TILE_SIDE,
  className,
}: {
  source: PreviewSource | undefined
  edit: PhotoEdit
  /** The pixels of its longer side. */
  side?: number
  className?: string
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const [seen, setSeen] = useState(false)
  const key = JSON.stringify(edit)

  useEffect(() => {
    if (!canvas.current) return
    let timer: ReturnType<typeof setTimeout> | undefined
    const observer = new IntersectionObserver((entries) => {
      clearTimeout(timer)
      if (entries.at(-1)?.isIntersecting) timer = setTimeout(() => setSeen(true), GLANCE_MS)
    })
    observer.observe(canvas.current)
    return () => {
      clearTimeout(timer)
      observer.disconnect()
    }
  }, [])

  useEffect(() => {
    if (!seen || !source) return
    let current = true
    const settings: PhotoEdit = JSON.parse(key)
    const draw = async () => {
      const { adjustments } = settings
      const plain = !adjustments || isNeutral(adjustments)
      const lut = plain ? undefined : await requestLut(adjustments, SMALL_LUT_SIZE, 'previews')
      if (lut && needsDetail(lut)) await findDetail(source.picture)
      if (!current || !canvas.current || !(plain || lut)) return
      paintCut(canvas.current, source.picture, draftOf(settings, source.size), source.size, side, lut)
    }
    void draw()
    return () => {
      current = false
    }
  }, [seen, source, key, side])

  return <canvas ref={canvas} aria-hidden width={1} height={1} className={cn('bg-muted object-cover', className)} />
}
