import { cn } from 'cn'
import { type CSSProperties, useEffect, useRef } from 'react'

import type { Subject } from '@/lib/color/subject'
import { maskMap } from '@/lib/mask-shape'
import { cropOf, type Draft, type Size } from '@/lib/photo-edit'

import { PersonLetter } from './person-choice'
import type { PersonTool } from './use-persons'

/** Lies over the photo with a tint and a letter on each person. A tap is for the stage, which knows one from a drag. */
export function PersonLayer({
  tool,
  draft,
  size,
  scale,
  corner,
  style,
}: {
  tool: PersonTool
  draft: Draft
  size: Size
  scale: number
  /** Where the frame of the crop begins here, whose pixels are `scale` of the screen each. */
  corner: { left: number; top: number }
  /** The place of the photo in that frame. */
  style: CSSProperties
}) {
  const { persons, pointed } = tool
  const map = maskMap(draft, size)
  const crop = cropOf(draft, size)
  const cut = {
    left: corner.left + crop.left * scale,
    top: corner.top + crop.top * scale,
    width: crop.width * scale,
    height: crop.height * scale,
  }
  return (
    <div
      aria-hidden
      className={cn('absolute overflow-hidden', pointed >= 0 && 'cursor-pointer')}
      style={cut}
      onPointerMove={(event) => {
        if (event.pointerType === 'touch') return
        const { left, top } = event.currentTarget.getBoundingClientRect()
        const at = { x: crop.left + (event.clientX - left) / scale, y: crop.top + (event.clientY - top) / scale }
        const index = tool.at(map.toPhoto(at))
        if (index !== pointed) tool.point(index)
      }}
      onPointerLeave={() => pointed >= 0 && tool.point(-1)}
    >
      <div className="absolute" style={{ left: -crop.left * scale, top: -crop.top * scale }}>
        {persons.map(
          ({ person, place, isFree }, index) =>
            place && (
              <Tint
                key={person.map}
                map={place.map}
                style={style}
                className={index === pointed ? 'opacity-100' : pointed >= 0 || !isFree ? 'opacity-15' : 'opacity-50'}
              />
            ),
        )}
        {persons.map(({ person, place }, index) => {
          if (!place?.middle) return null
          const { x, y } = map.toFrame(place.middle)
          return (
            <div
              key={person.map}
              className="pointer-events-none absolute -translate-1/2"
              style={{ left: x * scale, top: y * scale }}
            >
              <PersonLetter index={index} className={cn(index === pointed && 'bg-primary text-primary-foreground')} />
            </div>
          )
        })}
      </div>
    </div>
  )
}

function Tint({ map, style, className }: { map: Subject; style: CSSProperties; className: string }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const context = canvas.current?.getContext('2d')
    if (!canvas.current || !context) return
    const { width, height, cells } = map
    Object.assign(canvas.current, { width, height })
    const pixels = new ImageData(width, height)
    for (const [cell, part] of cells.entries()) pixels.data[4 * cell + 3] = part
    context.putImageData(pixels, 0, 0)
    context.globalCompositeOperation = 'source-in'
    context.fillStyle = getComputedStyle(canvas.current).color
    context.fillRect(0, 0, width, height)
  }, [map])
  return (
    <canvas
      ref={canvas}
      className={cn(
        'pointer-events-none absolute top-0 left-0 origin-top-left text-mask transition-opacity',
        className,
      )}
      style={style}
    />
  )
}
