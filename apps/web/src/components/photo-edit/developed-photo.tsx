import { cn } from 'cn'
import { type CSSProperties, useEffect, useRef, useState } from 'react'

import type { Lut } from '@/lib/color/lut'
import { type Painter, painterFor } from '@/lib/color/painter'

/** The photo in `image` with its light and colour, in the place `style` gives it. */
export function DevelopedPhoto({
  image,
  lut,
  shown,
  style,
}: {
  image: HTMLImageElement
  lut: Lut | undefined
  shown: boolean
  style: CSSProperties
}) {
  const host = useRef<HTMLDivElement>(null)
  const painter = useRef<Painter>(undefined)
  // The graphics card may fail at any time; then it goes on without.
  const [soft, setSoft] = useState(false)

  useEffect(() => {
    const made = painterFor(image, soft)
    if (!made || !host.current) return
    const { canvas } = made
    const onLost = () => setSoft(true)
    canvas.className = 'block size-full'
    canvas.addEventListener('webglcontextlost', onLost)
    host.current.append(canvas)
    painter.current = made
    return () => {
      canvas.removeEventListener('webglcontextlost', onLost)
      canvas.remove()
      made.dispose()
      painter.current = undefined
    }
  }, [image, soft])

  useEffect(() => {
    if (lut) painter.current?.draw(lut)
  }, [lut, image, soft])

  return (
    <div
      ref={host}
      aria-hidden
      className={cn('pointer-events-none absolute top-0 left-0 origin-top-left', !(shown && lut) && 'invisible')}
      style={style}
    />
  )
}
