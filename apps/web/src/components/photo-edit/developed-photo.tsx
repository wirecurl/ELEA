import { cn } from 'cn'
import { type CSSProperties, useEffect, useRef, useState } from 'react'

import type { Lut } from '@/lib/color/lut'
import { type Painter, painterFor } from '@/lib/color/painter'

import type { Developed } from './grain-layer'

/** The photo in `image` with its light and colour, in the place `style` gives it. */
export function DevelopedPhoto({
  image,
  lut,
  shown,
  style,
  onDrawn,
}: {
  image: HTMLImageElement
  lut: Lut | undefined
  shown: boolean
  style: CSSProperties
  onDrawn?: ((photo: Developed) => void) | undefined
}) {
  const host = useRef<HTMLDivElement>(null)
  const painter = useRef<Painter>(undefined)
  // The graphics card may fail at any time; then it goes on without.
  const [soft, setSoft] = useState(false)

  useEffect(() => {
    const made = painterFor(image, soft)
    if (!made || !host.current) return
    const { canvas } = made
    canvas.className = 'block size-full'
    host.current.append(canvas)
    painter.current = made
    return () => {
      canvas.remove()
      made.dispose()
      painter.current = undefined
    }
  }, [image, soft])

  useEffect(() => {
    if (!lut || !painter.current) return
    if (painter.current.draw(lut)) onDrawn?.({ canvas: painter.current.canvas })
    else setSoft(true)
  }, [lut, image, soft, onDrawn])

  return (
    <div
      ref={host}
      aria-hidden
      className={cn('pointer-events-none absolute top-0 left-0 origin-top-left', !(shown && lut) && 'invisible')}
      style={style}
    />
  )
}
