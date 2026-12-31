import { cn } from 'cn'
import { useEffect, useRef, useState } from 'react'

import type { PhotoEdit } from '@/lib/api/schema.gen'
import { SMALL_LUT_SIZE } from '@/lib/color/lut'
import { requestLut } from '@/lib/color/luts'
import { paintCut, withMaps } from '@/lib/color/painter'
import { draftOf, isPlain } from '@/lib/photo-edit'
import { lightUnder, withRetouch } from '@/lib/retouch/retouched'

import type { PreviewSource } from './use-preview-source'

/** The pixels of the longer side of a preview: sharp at the size of a tile. */
const TILE_SIDE = 224
/** How long a preview has to stay in sight to be drawn, so that a long list can be scrolled past. */
const GLANCE_MS = 80

/** A small picture of the photo with an edit, drawn once it is in sight. Noise and sharpness are not to be seen in it. */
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
      const plain = isPlain(settings)
      // Without its retouching it still tells what the light and colour are like.
      const photo = await withRetouch(source.picture, settings).catch(() => source.picture)
      const light = settings.raw && source.light ? await lightUnder(photo, source.light) : undefined
      const made = plain ? undefined : await requestLut(settings, SMALL_LUT_SIZE, photo, 'srgb', 'previews', light)
      // One whose subject cannot be loaded stays empty rather than showing something else.
      const lut = made && (await withMaps(photo, made, source.assetId).catch(() => undefined))
      if (!current || !canvas.current || !(plain || lut)) return
      paintCut(canvas.current, photo, draftOf(settings, source.size), source.size, side, lut)
    }
    void draw()
    return () => {
      current = false
    }
  }, [seen, source, key, side])

  return <canvas ref={canvas} aria-hidden width={1} height={1} className={cn('bg-muted object-cover', className)} />
}
