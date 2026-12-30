import { cn } from 'cn'
import { type ComponentProps, type KeyboardEvent, type PointerEvent, useId, useRef } from 'react'

import type { MaskCircle, MaskGradient } from '@/lib/api/schema.gen'
import {
  type MaskMap,
  maskMap,
  edgeTowards,
  middleOf,
  movedTo,
  onCircle,
  resizedTo,
  turnedBy,
  turnedTo,
  withEnd,
  withRadius,
} from '@/lib/mask-shape'
import type { MaskShape } from '@/lib/masks'
import { cropOf, type Draft, type Size, turnedSize } from '@/lib/photo-edit'
import { type Point, svgPoints } from '@/lib/projection'
import { m } from '@/paraglide/messages'

import { ARROWS, LONG_STEP, STEP } from './crop-frame'
import { useLetGo } from './use-let-go'

/** How far the handle that turns a circle is from it, in pixels of the screen. */
const TURN_GAP = 32
const TURN_STEP = 1
const LONG_TURN_STEP = 15
const CORNERS = 72

/** How far a finger goes, in pixels of the screen, before it moves something: a second one may be on its way. */
export const SLOP = 6
/** A second finger this soon after the first landed with it, in milliseconds. */
export const TOGETHER_MS = 300

/** What can be taken hold of: where it is in the frame, and what the shape becomes when it is somewhere else. */
interface Grip {
  point: Point
  change: (place: number[]) => MaskShape
}

interface Handle extends Grip {
  label: string
  /** What a screen reader says about where it is. */
  text: string
  large?: boolean
  /** What an arrow key does instead of moving it, by a small or a long step one way. */
  turn?: (degrees: number) => MaskShape
}

/** A line across everything through a place of a gradient, at right angles to its way in the photo. */
function lineThrough({ toFrame }: MaskMap, { from, to }: MaskGradient, place: number[], reach: number): [Point, Point] {
  const [acrossX, acrossY] = [from[1] - to[1], to[0] - from[0]]
  const length = Math.hypot(acrossX, acrossY) * 100
  const [at, beside] = [place, [place[0] + acrossX / length, place[1] + acrossY / length]].map(toFrame)
  const step = Math.hypot(beside.x - at.x, beside.y - at.y)
  const [x, y] = [((beside.x - at.x) / step) * reach, ((beside.y - at.y) / step) * reach]
  return [
    { x: at.x - x, y: at.y - y },
    { x: at.x + x, y: at.y + y },
  ]
}

/** The outline of a circle in the frame, `part` of its size. */
const outlineOf = ({ toFrame }: MaskMap, circle: MaskCircle, part: number) =>
  Array.from({ length: CORNERS }, (_, corner) => {
    const angle = (corner / CORNERS) * 2 * Math.PI
    return toFrame(onCircle(circle, part * Math.cos(angle), part * Math.sin(angle)))
  })

/**
 * One shape of a mask over the photo, which lies in an element of the turned photo's size times `scale`. Its handles are
 * dragged or take the arrow keys.
 */
export function MaskFrame({
  shape,
  name,
  isFurther,
  draft,
  size,
  scale,
  onChange,
  onMoving,
  onSettle,
}: {
  shape: MaskShape
  /** What it is called among the shapes of its mask. */
  name: string | undefined
  /** Whether it is not the own one of its mask, which goes with that. */
  isFurther: boolean
  draft: Draft
  size: Size
  scale: number
  onChange: (shape: MaskShape) => void
  /** Whether the shape is being moved. */
  onMoving: (moving: boolean) => void
  /** Follows the last change of a drag, and every other change. */
  onSettle: () => void
}) {
  const drag = useRef<{
    pointer: number
    x: number
    y: number
    grip: Grip
    shape: MaskShape
    since: number
    waits: boolean
  }>(undefined)
  useLetGo(() => {
    drag.current = undefined
  })
  const drawing = useRef<SVGSVGElement>(null)
  const clip = useId()
  const crop = cropOf(draft, size)
  const frame = turnedSize(size, draft.quarterTurns)
  const map = maskMap(draft, size)
  const { gradient, circle } = shape
  const middle = middleOf(shape)
  if (!middle) return null

  const position = ({ x, y }: Point) =>
    m.edit_crop_position({ left: Math.round((100 * x) / frame.width), top: Math.round((100 * y) / frame.height) })
  const at = (place: number[], change: Grip['change']): Grip => ({ point: map.toFrame(place), change })
  const named = (label: string, grip: Grip): Handle => ({ ...grip, label, text: position(grip.point) })
  const whole = at(middle, (place) => movedTo(shape, place))
  const ends = gradient && {
    from: at(gradient.from, (place) => withEnd(shape, 'from', place)),
    to: at(gradient.to, (place) => withEnd(shape, 'to', place)),
  }
  const handles: Handle[] = [
    { ...named(m.edit_mask_move(), whole), large: true },
    ...(ends ? [named(m.edit_mask_from(), ends.from), named(m.edit_mask_to(), ends.to)] : []),
    ...(circle ? circleHandles(shape, circle, map, whole.point, TURN_GAP / scale) : []),
  ]

  /** Takes hold of the outline of a circle where the pointer is, which makes all of it larger or smaller. */
  const edgeGrip = (held: MaskCircle) => (point: Point) =>
    at(edgeTowards(held, map.toPhoto(point)), (place) => resizedTo(shape, place))

  /** Follows the pointer from where it went down, wherever on the thing that was. */
  const pointer = (taken: Grip | ((point: Point) => Grip)) => ({
    onPointerDown: (event: PointerEvent) => {
      if (event.button !== 0 || drag.current) return
      event.stopPropagation()
      event.currentTarget.setPointerCapture(event.pointerId)
      const origin = drawing.current?.getBoundingClientRect()
      const down = {
        x: (event.clientX - (origin?.left ?? 0)) / scale,
        y: (event.clientY - (origin?.top ?? 0)) / scale,
      }
      const grip = typeof taken === 'function' ? taken(down) : taken
      const [x, y] = [grip.point.x - event.clientX / scale, grip.point.y - event.clientY / scale]
      const waits = event.pointerType === 'touch'
      drag.current = { pointer: event.pointerId, x, y, grip, shape, since: event.timeStamp, waits }
      onMoving(true)
    },
    onPointerMove: (event: PointerEvent) => {
      const start = drag.current
      if (start?.pointer !== event.pointerId) return
      const point = { x: start.x + event.clientX / scale, y: start.y + event.clientY / scale }
      const way = Math.hypot(point.x - start.grip.point.x, point.y - start.grip.point.y)
      if (start.waits && way * scale < SLOP) return
      start.waits = false
      onChange(start.grip.change(map.toPhoto(point)))
    },
    onPointerUp: () => {
      drag.current = undefined
    },
    onLostPointerCapture: (event: PointerEvent) => {
      const start = drag.current
      // It was not let go but taken away, by a second finger that zooms.
      if (start && !start.waits && event.timeStamp - start.since < TOGETHER_MS) onChange(start.shape)
      drag.current = undefined
      onMoving(false)
      onSettle()
    },
  })
  const keys =
    ({ point, change, turn }: Handle) =>
    (event: KeyboardEvent) => {
      const arrow = ARROWS.get(event.key)
      if (!arrow || event.altKey || event.ctrlKey || event.metaKey) return
      event.preventDefault()
      event.stopPropagation()
      onMoving(true)
      const [right, down] = arrow
      if (turn) onChange(turn((right + down) * (event.shiftKey ? LONG_TURN_STEP : TURN_STEP)))
      else {
        const step = (event.shiftKey ? LONG_STEP : STEP) * Math.max(frame.width, frame.height)
        onChange(change(map.toPhoto({ x: point.x + right * step, y: point.y + down * step })))
      }
      onSettle()
    }

  const reach = frame.width + frame.height
  const onScreen = (points: readonly Point[]) => points.map(({ x, y }) => ({ x: x * scale, y: y * scale }))
  const lines =
    gradient && ends
      ? [
          { grip: whole, points: lineThrough(map, gradient, middle, reach), dashed: false },
          { grip: ends.from, points: lineThrough(map, gradient, gradient.from, reach), dashed: true },
          { grip: ends.to, points: lineThrough(map, gradient, gradient.to, reach), dashed: true },
        ]
      : []
  const turning = handles.find(({ turn }) => turn)

  return (
    <>
      <svg
        ref={drawing}
        aria-hidden
        className="pointer-events-none absolute top-0 left-0 size-px overflow-visible fill-none"
      >
        {/* They have no end of their own. */}
        <clipPath id={clip}>
          <rect x={crop.left * scale} y={crop.top * scale} width={crop.width * scale} height={crop.height * scale} />
        </clipPath>
        <g clipPath={`url(#${clip})`}>
          {lines.map(({ grip, points, dashed }, index) => (
            <Line key={index} points={onScreen(points)} dashed={dashed} {...pointer(grip)} />
          ))}
        </g>
        {circle && (
          <>
            <polygon
              points={svgPoints(onScreen(outlineOf(map, circle, 1)))}
              className="pointer-events-auto cursor-move touch-none fill-transparent"
              {...pointer(whole)}
            />
            {circle.feather > 0 && (
              <Line points={onScreen(outlineOf(map, circle, 1 - circle.feather / 100))} closed dashed />
            )}
            {turning && <Line points={onScreen([map.toFrame(onCircle(circle, 0, -1)), turning.point])} />}
            <Line points={onScreen(outlineOf(map, circle, 1))} closed {...pointer(edgeGrip(circle))} />
          </>
        )}
      </svg>
      <div role="group" aria-label={name} className="contents">
        {handles.map((handle) => (
          <div
            key={handle.label}
            role="slider"
            tabIndex={0}
            aria-label={handle.label}
            aria-roledescription={isFurther ? m.edit_shape_handle() : m.edit_mask_handle()}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round((100 * handle.point.x) / frame.width)}
            aria-valuetext={handle.text}
            onKeyDown={keys(handle)}
            onKeyUp={() => onMoving(false)}
            onBlur={() => onMoving(false)}
            {...pointer(handle)}
            className="group/handle absolute -mt-5 -ml-5 flex size-10 cursor-move touch-none items-center justify-center outline-none"
            style={{ left: handle.point.x * scale, top: handle.point.y * scale }}
          >
            <span
              className={cn(
                'rounded-full bg-scrim-foreground shadow ring-1 ring-scrim group-focus-visible/handle:ring-3 group-focus-visible/handle:ring-ring',
                handle.large ? 'size-4.5' : 'size-3',
              )}
            />
          </div>
        ))}
      </div>
    </>
  )
}

/** The outlines of the other shapes of a mask, thin and not to be taken hold of. */
export function OtherShapes({
  shapes,
  draft,
  size,
  scale,
}: {
  shapes: readonly MaskShape[]
  draft: Draft
  size: Size
  scale: number
}) {
  const clip = useId()
  const crop = cropOf(draft, size)
  const frame = turnedSize(size, draft.quarterTurns)
  const map = maskMap(draft, size)
  const reach = frame.width + frame.height
  const lines = shapes.flatMap(({ gradient, circle }) => [
    ...(gradient ? [gradient.from, gradient.to].map((end) => lineThrough(map, gradient, end, reach)) : []),
    ...(circle ? [outlineOf(map, circle, 1)] : []),
  ])
  if (lines.length === 0) return null
  return (
    <svg
      aria-hidden
      data-slot="other-shapes"
      className="pointer-events-none absolute top-0 left-0 size-px overflow-visible fill-none opacity-70"
    >
      <clipPath id={clip}>
        <rect x={crop.left * scale} y={crop.top * scale} width={crop.width * scale} height={crop.height * scale} />
      </clipPath>
      <g clipPath={`url(#${clip})`}>
        {lines.map((points, index) => {
          const line = svgPoints(points.map(({ x, y }) => ({ x: x * scale, y: y * scale })))
          return (
            <g key={index}>
              <polygon points={line} strokeWidth={2} className="stroke-scrim" />
              <polygon points={line} strokeWidth={1} className="stroke-scrim-foreground" />
            </g>
          )
        })}
      </g>
    </svg>
  )
}

function circleHandles(shape: MaskShape, circle: MaskCircle, map: MaskMap, middle: Point, gap: number): Handle[] {
  const [wide, high] = circle.radii
  const percent = (radius: number) => m.edit_percent({ percent: Math.round(200 * radius) })
  const side = (axis: 0 | 1, way: -1 | 1): Handle => ({
    label: axis === 0 ? (way < 0 ? m.edit_mask_left() : m.edit_mask_right()) : m.edit_mask_bottom(),
    text: percent(axis === 0 ? wide : high),
    point: map.toFrame(axis === 0 ? onCircle(circle, way, 0) : onCircle(circle, 0, way)),
    change: (place) => withRadius(shape, axis, place),
  })
  const top = map.toFrame(onCircle(circle, 0, -1))
  const length = Math.hypot(top.x - middle.x, top.y - middle.y)
  const further = 1 + gap / length
  return [
    side(0, -1),
    side(0, 1),
    side(1, 1),
    {
      label: m.edit_mask_turn(),
      text: m.edit_mask_degrees({ degrees: circle.angle ?? 0 }),
      point: { x: middle.x + (top.x - middle.x) * further, y: middle.y + (top.y - middle.y) * further },
      change: (place) => turnedTo(shape, place),
      turn: (degrees) => turnedBy(shape, degrees),
    },
  ]
}

/** A white line that shows on any ground, wide enough to be taken when it does something. */
export function Line({
  points,
  closed = false,
  dashed = false,
  ...grip
}: {
  points: readonly Point[]
  closed?: boolean
  dashed?: boolean
} & Omit<ComponentProps<'polyline'>, 'points'>) {
  const line = svgPoints(closed ? [...points, points[0]] : points)
  return (
    <>
      <polyline points={line} strokeWidth={3} className="stroke-scrim" />
      <polyline
        points={line}
        strokeWidth={1.5}
        strokeDasharray={dashed ? '6 5' : undefined}
        className="stroke-scrim-foreground"
      />
      {grip.onPointerDown && (
        <polyline
          points={line}
          strokeWidth={24}
          className="pointer-events-auto touch-none stroke-transparent"
          {...grip}
        />
      )}
    </>
  )
}
