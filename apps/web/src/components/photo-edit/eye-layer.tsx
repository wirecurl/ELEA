import { cn } from 'cn'
import { type PointerEvent, useRef, useState } from 'react'

import { maskMap } from '@/lib/mask-shape'
import { cropOf, type Draft, type Size } from '@/lib/photo-edit'
import type { Point } from '@/lib/projection'
import { inPhoto } from '@/lib/retouch/shape'
import { m } from '@/paraglide/messages'

import { SLOP } from './mask-frame'
import { MOUSE_SLOP, nearOf, reachOf } from './near'
import { Circle } from './spot-layer'
import type { Eyes } from './use-eyes'
import { useLetGo } from './use-let-go'

/** How far a ring stays off the pupil, and how small it is at least, so that what became of that can be seen. */
const GAP = 3
const LEAST_RING = 8

/** What a pointer that is down does. */
interface Drag {
  pointer: number
  index: number
  /** Where it went down, and where the eye was then. */
  from: Point
  start: Point
  /** Whether it has not gone far enough yet to be more than a tap. */
  waits: boolean
}

/**
 * Lies over the photo with a ring around each eye, which can be dragged to another pupil. A tap beside them is for the
 * photo below, as is a drag, which moves that.
 */
export function EyeLayer({
  tool,
  draft,
  size,
  scale,
  corner,
}: {
  tool: Eyes
  draft: Draft
  size: Size
  scale: number
  /** Where the frame of the crop begins here, whose pixels are `scale` of the screen each. */
  corner: { left: number; top: number }
}) {
  const { eyes, chosen, waiting, shows } = tool
  const drag = useRef<Drag>(undefined)
  const [moved, setMoved] = useState<Point>()
  const letGo = () => {
    drag.current = undefined
    setMoved(undefined)
  }
  useLetGo(letGo)

  const map = maskMap(draft, size)
  const crop = cropOf(draft, size)
  const pixelsAt = (place: readonly number[]) => map.scaleAt(map.toFrame(place)) * scale
  const onScreen = (place: readonly number[]): Point => {
    const { x, y } = map.toFrame(place)
    return { x: corner.left + x * scale, y: corner.top + y * scale }
  }
  const rings = eyes.map((eye) => {
    const { x, y } = map.toFrame(eye.at)
    const isSeen = x >= crop.left && y >= crop.top && x <= crop.left + crop.width && y <= crop.top + crop.height
    return {
      ...onScreen(eye.at),
      isSeen,
      radius: Math.max(eye.radius * pixelsAt(eye.at) + GAP, LEAST_RING),
      isMoving: waiting.some(({ replaces }) => replaces === eye),
    }
  })

  const pointOf = (event: PointerEvent<HTMLElement>): Point => {
    const { left, top } = event.currentTarget.getBoundingClientRect()
    return { x: event.clientX - left, y: event.clientY - top }
  }
  /** The eye that a pointer takes there. */
  const eyeAt = ({ x, y }: Point, near: number): number => {
    const far = rings.map((ring) =>
      ring.isSeen && shows ? Math.hypot(ring.x - x, ring.y - y) - Math.max(ring.radius, near) : Infinity,
    )
    const least = Math.min(...far)
    return least <= 0 ? far.indexOf(least) : -1
  }
  const end = (event: PointerEvent<HTMLElement>) => {
    const { pointer, index, waits, from, start } = drag.current ?? {}
    if (pointer !== event.pointerId || index === undefined || !from || !start) return
    letGo()
    // A second finger took it away.
    if (waits || event.type === 'lostpointercapture') return
    const { x, y } = pointOf(event)
    const to = { x: start.x + x - from.x - corner.left, y: start.y + y - from.y - corner.top }
    const at = inPhoto(map.toPhoto({ x: to.x / scale, y: to.y / scale }), size)
    tool.move(index, { at, reach: reachOf(event.pointerType, pixelsAt(at)) })
  }

  return (
    <div
      className="absolute inset-0 touch-none overflow-hidden"
      onPointerDown={(event) => {
        if (event.button !== 0 || drag.current) return
        const from = pointOf(event)
        const index = eyeAt(from, nearOf(event.pointerType))
        if (index < 0) return
        event.stopPropagation()
        event.currentTarget.setPointerCapture(event.pointerId)
        tool.choose(index)
        const { x, y } = rings[index]
        drag.current = { pointer: event.pointerId, index, from, start: { x, y }, waits: true }
      }}
      onPointerMove={(event) => {
        const now = drag.current
        const { x, y } = pointOf(event)
        if (!now) {
          event.currentTarget.style.cursor = eyeAt({ x, y }, nearOf(event.pointerType)) < 0 ? '' : 'move'
          return
        }
        if (now.pointer !== event.pointerId) return
        const way = { x: x - now.from.x, y: y - now.from.y }
        if (now.waits && Math.hypot(way.x, way.y) < (event.pointerType === 'touch' ? SLOP : MOUSE_SLOP)) return
        now.waits = false
        setMoved({ x: now.start.x + way.x, y: now.start.y + way.y })
      }}
      onPointerUp={end}
      onLostPointerCapture={end}
    >
      <svg aria-hidden className="pointer-events-none absolute inset-0 size-full overflow-visible fill-none">
        {waiting.map(({ at }, index) => {
          const { x, y } = onScreen(at)
          return (
            <g key={index} className="motion-safe:animate-pulse">
              <Circle cx={x} cy={y} r={LEAST_RING} />
            </g>
          )
        })}
        {rings.map(({ x, y, radius, isSeen, isMoving }, index) => {
          const isChosen = index === chosen
          const middle = (isChosen && moved) || { x, y }
          return (
            isSeen &&
            shows &&
            !isMoving && (
              <g key={index} className={cn(!isChosen && 'opacity-60')}>
                <Circle cx={middle.x} cy={middle.y} r={radius} />
              </g>
            )
          )
        })}
      </svg>
      {rings.map(
        ({ x, y, radius, isSeen }, index) =>
          isSeen && (
            <button
              key={index}
              type="button"
              aria-label={m.edit_eye_name({ number: index + 1 })}
              aria-description={m.edit_eye_handle()}
              aria-current={index === chosen || undefined}
              onFocus={() => {
                if (index !== chosen) tool.choose(index)
              }}
              className="pointer-events-none absolute -translate-1/2 rounded-full outline-none focus-visible:ring-3 focus-visible:ring-ring"
              style={{ left: x, top: y, width: 2 * radius, height: 2 * radius }}
            />
          ),
      )}
    </div>
  )
}
