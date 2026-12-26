import { cn } from 'cn'
import { type CSSProperties, useLayoutEffect, useRef } from 'react'

import type { Lut } from '@/lib/color/lut'
import type { Piece } from '@/lib/color/painter'

import { DevelopedPhoto } from './developed-photo'
import type { CloseUp } from './use-close-up'

/** A piece of the photo in `image` in more pixels, in the place `style` gives the photo, with its light and colour. */
export function CloseUpLayer({
  image,
  piece,
  lut,
  plain,
  style,
  onDrawn,
}: {
  image: HTMLImageElement
  piece: NonNullable<CloseUp['piece']>
  lut: Lut | undefined
  /** Whether it shows as it is in the file. */
  plain: boolean
  style: CSSProperties
  onDrawn?: ((piece: Piece) => void) | undefined
}) {
  const host = useRef<HTMLDivElement>(null)
  const { picture, area } = piece
  useLayoutEffect(() => {
    host.current?.replaceChildren(picture)
  }, [picture])
  const percent = (part: number) => `${100 * part}%`
  const place = {
    left: percent(area.left),
    top: percent(area.top),
    width: percent(area.width),
    height: percent(area.height),
  }
  return (
    <div aria-hidden className="pointer-events-none absolute top-0 left-0 origin-top-left" style={style}>
      <div ref={host} className={cn('absolute *:block *:size-full', !plain && 'invisible')} style={place} />
      <DevelopedPhoto image={image} piece={piece} lut={lut} shown={!plain} style={place} onDrawn={onDrawn} />
    </div>
  )
}
