import { type PointerEvent, useRef } from 'react'

import { maskMap } from '@/lib/mask-shape'
import type { Draft, Rect, Size } from '@/lib/photo-edit'

import { SLOP, TOGETHER_MS } from './mask-frame'
import type { AimTool } from './use-aim'
import { useLetGo } from './use-let-go'

/** How far the pointer goes for one step, in pixels of the screen. */
const STEP = 2

/** Lies over the photo: a drag up or down changes the colour it begins on. */
export function AimLayer({
  tool,
  draft,
  size,
  view,
  scale,
  corner,
}: {
  tool: Pick<AimTool, 'begin' | 'move' | 'end'>
  draft: Draft
  size: Size
  /** What the crop leaves of the photo. */
  view: Rect
  scale: number
  /** Where that begins here, whose pixels are `scale` of the screen each. */
  corner: { left: number; top: number }
}) {
  const drag = useRef<{ pointer: number; y: number; since: number; waits: boolean }>(undefined)
  const end = () => {
    drag.current = undefined
    tool.end()
  }
  useLetGo(() => {
    if (drag.current) end()
  })
  return (
    <div
      aria-hidden
      className="absolute inset-0 touch-none"
      onPointerDown={(event) => {
        if (event.button !== 0) return
        event.stopPropagation()
        if (drag.current) return
        const { left, top } = event.currentTarget.getBoundingClientRect()
        const [x, y] = [(event.clientX - left - corner.left) / scale, (event.clientY - top - corner.top) / scale]
        if (x < 0 || y < 0 || x >= view.width || y >= view.height) return
        if (!tool.begin(maskMap(draft, size).toPhoto({ x: view.left + x, y: view.top + y }))) return
        event.currentTarget.setPointerCapture(event.pointerId)
        const { pointerId: pointer, clientY, timeStamp: since } = event
        drag.current = { pointer, y: clientY, since, waits: event.pointerType === 'touch' }
      }}
      onPointerMove={(event: PointerEvent) => {
        const start = drag.current
        if (start?.pointer !== event.pointerId) return
        const way = start.y - event.clientY
        if (start.waits && Math.abs(way) < SLOP) return
        start.waits = false
        tool.move(way / STEP)
      }}
      onPointerUp={(event) => {
        if (event.pointerId === drag.current?.pointer) end()
      }}
      onLostPointerCapture={(event) => {
        const start = drag.current
        if (event.pointerId !== start?.pointer) return
        // It was not let go but taken away, by a second finger that zooms.
        if (event.timeStamp - start.since < TOGETHER_MS) tool.move(0)
        end()
      }}
      onDoubleClick={(event) => event.stopPropagation()}
    />
  )
}
