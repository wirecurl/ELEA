import { cn } from 'cn'
import { useEffect, useRef, useState } from 'react'

import { isNeutral } from '@/lib/adjustments'
import type { PhotoEdit } from '@/lib/api/schema.gen'
import { SMALL_LUT_SIZE } from '@/lib/color/lut'
import { requestLut } from '@/lib/color/luts'
import { cutPicture, paint } from '@/lib/color/painter'
import { draftOf, type Size } from '@/lib/photo-edit'

/** The pixels of the longer side of a preview: sharp at the largest size it is shown in. */
const SIDE = 224
/** How long a preview has to stay in sight to be drawn, so that a long list can be scrolled past. */
const GLANCE_MS = 80

/** What previews of a photo are drawn from: a small copy of its file, and the size of the file. */
export interface PreviewSource {
  picture: HTMLCanvasElement
  size: Size
}

/** A small picture of the photo with an edit, drawn once it is in sight. */
export function EditPreview({
  source,
  edit,
  className,
}: {
  source: PreviewSource | undefined
  edit: PhotoEdit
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
    const picture = cutPicture(source.picture, draftOf(settings, source.size), source.size, SIDE)
    const draw = async () => {
      const { adjustments } = settings
      const plain = !adjustments || isNeutral(adjustments)
      const lut = plain ? undefined : await requestLut(adjustments, SMALL_LUT_SIZE, 'previews')
      if (current && canvas.current && picture && (plain || lut)) paint(canvas.current, picture, lut)
    }
    void draw()
    return () => {
      current = false
    }
  }, [seen, source, key])

  return <canvas ref={canvas} aria-hidden width={1} height={1} className={cn('bg-muted object-cover', className)} />
}
