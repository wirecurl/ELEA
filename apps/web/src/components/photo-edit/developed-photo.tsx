import { cn } from 'cn'
import { type CSSProperties, useLayoutEffect, useRef, useState } from 'react'

import type { Lut } from '@/lib/color/lut'
import { WHOLE } from '@/lib/photo-edit'
import { type Painter, painterFor, type Piece, type Source } from '@/lib/color/painter'

/** The photo in `image`, or a `piece` of it, with its light and colour, in the place `style` gives that. */
export function DevelopedPhoto({
  image,
  piece,
  lut,
  shown,
  style,
  onDrawn,
}: {
  image: Source
  piece?: Piece
  lut: Lut | undefined
  shown: boolean
  style: CSSProperties
  /** Gets what was drawn, each time as a new object. */
  onDrawn?: ((drawn: Piece) => void) | undefined
}) {
  const host = useRef<HTMLDivElement>(null)
  const painter = useRef<Painter>(undefined)
  // The graphics card may fail at any time; then it goes on without.
  const [soft, setSoft] = useState(false)

  // Before the next frame, as the place of a piece changes with it.
  useLayoutEffect(() => {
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

  useLayoutEffect(() => {
    if (piece) painter.current?.take(piece)
  }, [image, soft, piece])

  useLayoutEffect(() => {
    if (!lut || !painter.current) return
    // Only drawing tells that the card failed.
    // oxlint-disable-next-line react/set-state-in-effect
    if (!painter.current.draw(lut)) setSoft(true)
    else onDrawn?.({ picture: painter.current.canvas, area: piece?.area ?? WHOLE })
  }, [lut, image, soft, piece, onDrawn])

  return (
    <div
      ref={host}
      aria-hidden
      className={cn('pointer-events-none absolute top-0 left-0 origin-top-left', !(shown && lut) && 'invisible')}
      style={style}
    />
  )
}
