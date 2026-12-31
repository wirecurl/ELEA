import { type PointerEvent, useRef } from 'react'

import type { BrushStroke } from '@/lib/api/schema.gen'
import { cellsShown, coverageSize, type OpenStroke, openStroke } from '@/lib/color/coverage'
import { sizeOf, type Source } from '@/lib/color/painter'
import type { SubjectMap } from '@/lib/color/subject'
import { maskMap } from '@/lib/mask-shape'
import type { Draft, Size } from '@/lib/photo-edit'
import { erasesShape, radiusOn, strokeAlong } from '@/lib/stroke'

import type { ShowCells } from './mask-area'
import { TOGETHER_MS } from './mask-frame'
import { useLetGo } from './use-let-go'
import type { MaskTool } from './use-masks'

/** A stroke while the pointer draws it. */
interface Drawing {
  pointer: number
  since: number
  brush: Omit<BrushStroke, 'points'>
  path: number[][]
  open: OpenStroke
}

/** Lies over the photo and paints in a mask of it. The brush has a size on the screen, so a closer look is a finer one. */
export function BrushLayer({
  tool,
  image,
  subject,
  draft,
  size,
  scale,
  corner,
  onCells,
}: {
  tool: MaskTool
  image: Source
  /** Where the subject of the mask is in that, if it is of one. */
  subject: SubjectMap | undefined
  draft: Draft
  size: Size
  scale: number
  /** Where the frame of the crop begins here, whose pixels are `scale` of the screen each. */
  corner: { left: number; top: number }
  onCells: ShowCells
}) {
  const drawing = useRef<Drawing>(undefined)
  const ring = useRef<SVGSVGElement>(null)
  const { brush, room } = tool
  const map = maskMap(draft, size)
  const photo = sizeOf(image)
  const whole = { left: 0, top: 0, ...coverageSize(photo) }

  const at = ({ clientX, clientY }: { clientX: number; clientY: number }, element: Element) => {
    const { left, top } = element.getBoundingClientRect()
    const [x, y] = [clientX - left, clientY - top]
    const point = { x: (x - corner.left) / scale, y: (y - corner.top) / scale }
    const long = map.scaleAt(point) * scale
    return { x, y, place: map.toPhoto(point), long }
  }
  const follow = (event: PointerEvent) => {
    if (!ring.current) return
    const { x, y, long } = at(event, event.currentTarget)
    const radius = (drawing.current?.brush.radius ?? radiusOn(brush, long)) * long
    const { style } = ring.current
    style.visibility = 'visible'
    style.translate = `${x - radius}px ${y - radius}px`
    style.width = `${2 * radius}px`
    style.height = `${2 * radius}px`
  }
  const goOn = (places: number[][]) => {
    for (const place of places) {
      drawing.current?.path.push(place)
      const changed = drawing.current?.open.to(place)
      if (changed && drawing.current) onCells(drawing.current.open.cells, changed)
    }
  }
  const end = (keeps: boolean) => {
    const { path, brush: used } = drawing.current ?? {}
    drawing.current = undefined
    if (!path || !used) return
    if (keeps) tool.addStroke(strokeAlong(path, used, room))
    else onCells(cellsShown(tool.mask ?? {}, photo, subject?.parts), whole)
    tool.setMoving(false)
  }
  useLetGo(() => end(false))

  return (
    <div
      aria-hidden
      className="absolute inset-0 cursor-none touch-none overflow-hidden"
      onPointerDown={(event) => {
        if (event.button !== 0) return
        event.stopPropagation()
        if (drawing.current || room < 1 || !tool.drawn || !tool.shape) return
        event.currentTarget.setPointerCapture(event.pointerId)
        const { place, long } = at(event, event.currentTarget)
        const used = {
          radius: radiusOn(brush, long),
          softness: brush.softness,
          ...(erasesShape(brush, tool.shape) && { erases: true }),
        }
        const open = openStroke(tool.drawn, tool.index, photo, used, subject?.parts)
        drawing.current = { pointer: event.pointerId, since: event.timeStamp, brush: used, path: [], open }
        tool.setMoving(true)
        follow(event)
        // A mask that is left only within its new shape goes everywhere else.
        if (tool.begins === 'shape') onCells(open.cells, whole)
        goOn([place])
      }}
      onPointerMove={(event) => {
        const { currentTarget: element, nativeEvent } = event
        if (drawing.current && drawing.current.pointer !== event.pointerId) return
        follow(event)
        if (!drawing.current) return
        // A fast pointer went further between two frames than its last place tells.
        const events = nativeEvent.getCoalescedEvents?.() ?? []
        goOn((events.length > 0 ? events : [nativeEvent]).map((each) => at(each, element).place))
      }}
      onPointerUp={(event) => {
        if (event.pointerId === drawing.current?.pointer) end(true)
      }}
      onLostPointerCapture={(event) => {
        // It was taken away: by a second finger, which at once means that this was to be no stroke.
        if (event.pointerId === drawing.current?.pointer) end(event.timeStamp - drawing.current.since >= TOGETHER_MS)
      }}
      onPointerLeave={() => {
        if (ring.current) ring.current.style.visibility = 'hidden'
      }}
      onDoubleClick={(event) => event.stopPropagation()}
    >
      <svg
        ref={ring}
        className="invisible absolute top-0 left-0 overflow-visible fill-none"
        viewBox="0 0 100 100"
        preserveAspectRatio="none"
      >
        <circle cx={50} cy={50} r={50} vectorEffect="non-scaling-stroke" strokeWidth={3} className="stroke-scrim" />
        <circle
          cx={50}
          cy={50}
          r={50}
          vectorEffect="non-scaling-stroke"
          strokeWidth={1.5}
          className="stroke-scrim-foreground"
        />
        {brush.softness > 0 && (
          <circle
            cx={50}
            cy={50}
            r={50 - brush.softness / 2}
            vectorEffect="non-scaling-stroke"
            strokeWidth={1}
            strokeDasharray="4 4"
            className="stroke-scrim-foreground"
          />
        )}
      </svg>
    </div>
  )
}
