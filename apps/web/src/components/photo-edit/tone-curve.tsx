import { cn } from 'cn'
import { PlusIcon, Trash2Icon } from 'lucide-react'
import { type KeyboardEvent, type PointerEvent, useRef, useState } from 'react'

import { ActionButton } from '@/components/selection/action-button'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { CURVES, type CurveName, MAX_CURVE_POINTS, STRAIGHT, withCurve } from '@/lib/adjustments'
import type { CurvePoint } from '@/lib/api/schema.gen'
import { CURVE_END, spline } from '@/lib/color/curve'
import { m } from '@/paraglide/messages'

import { EditSection } from './edit-section'
import type { AdjustProps } from './light-controls'
import { useLetGo } from './use-let-go'
import { CURVE_NAMES } from '@/lib/setting-names'

/** The least distance between two points, so that a new one can be taken apart from its neighbours. */
const GAP = 4
const LONG_STEP = 10

const COLOURS: Record<CurveName, string> = {
  master: 'text-foreground',
  red: 'text-channel-red',
  green: 'text-channel-green',
  blue: 'text-channel-blue',
}

const within = (value: number, low: number, high: number) => Math.min(Math.max(value, low), high)

/** The points with the one at `index` moved, between its neighbours. */
function moved(points: readonly CurvePoint[], index: number, x: number, y: number): CurvePoint[] {
  const low = index === 0 ? 0 : points[index - 1].x + GAP
  const high = index === points.length - 1 ? CURVE_END : points[index + 1].x - GAP
  const next = { x: Math.round(within(x, low, Math.max(low, high))), y: Math.round(within(y, 0, CURVE_END)) }
  return points.map((point, at) => (at === index ? next : point))
}

/** The points with one more on the curve at `x`, and where it is; `undefined` when there is no room for it. */
function added(
  points: readonly CurvePoint[],
  x: number,
  y?: number,
): { points: CurvePoint[]; index: number } | undefined {
  const index = points.findIndex((point) => point.x > x)
  if (points.length >= MAX_CURVE_POINTS || index < 1) return undefined
  if (x - points[index - 1].x < GAP || points[index].x - x < GAP) return undefined
  const height = y ?? (spline(points)?.(x / CURVE_END) ?? x / CURVE_END) * CURVE_END
  const point = { x: Math.round(x), y: Math.round(within(height, 0, CURVE_END)) }
  return { points: points.toSpliced(index, 0, point), index }
}

/** Tone curves for all channels together and for each, with points that are dragged or moved by the arrow keys. */
export function ToneCurve({ adjustments, disabled, onAdjust, onSettle }: AdjustProps) {
  const [name, setName] = useState<CurveName>('master')
  const [selected, setSelected] = useState(0)
  const area = useRef<SVGSVGElement>(null)
  const drag = useRef<{ pointer: number; index: number }>(undefined)
  useLetGo(() => {
    drag.current = undefined
  })
  const given = adjustments.curves?.[name]
  const points = given && given.length > 1 ? given : STRAIGHT
  const bend = spline(points)
  const path = Array.from({ length: 65 }, (_, step) => {
    const x = step / 64
    return `${x * CURVE_END},${CURVE_END - (bend?.(x) ?? x) * CURVE_END}`
  }).join(' ')

  const change = (next: CurvePoint[]) => onAdjust(withCurve(adjustments, name, next), `curves.${name}`)
  const place = (event: PointerEvent): CurvePoint => {
    const box = area.current?.getBoundingClientRect()
    if (!box) return { x: 0, y: 0 }
    return {
      x: ((event.clientX - box.left) / box.width) * CURVE_END,
      y: (1 - (event.clientY - box.top) / box.height) * CURVE_END,
    }
  }
  const isInner = (index: number) => index > 0 && index < points.length - 1
  const remove = (index: number) => {
    if (!isInner(index)) return
    change(points.toSpliced(index, 1))
    onSettle()
    setSelected(index - 1)
    area.current?.querySelector<SVGElement>(`[data-point="${index - 1}"]`)?.focus()
  }
  /** Puts a point in the middle of the widest gap. */
  const add = () => {
    const gaps = points.slice(1).map((point, index) => ({ width: point.x - points[index].x, at: points[index].x }))
    const widest = gaps.reduce((best, gap) => (gap.width > best.width ? gap : best))
    const next = added(points, widest.at + widest.width / 2)
    if (!next) return
    change(next.points)
    onSettle()
    setSelected(next.index)
  }

  const onPointerDown = (event: PointerEvent<SVGSVGElement>) => {
    if (event.button !== 0 || disabled || drag.current) return
    const { x, y } = place(event)
    // A finger is not that precise: near a point, it means that point.
    const near = (event.pointerType === 'touch' ? 24 : 12) * (CURVE_END / event.currentTarget.clientWidth)
    const distances = points.map((point) => Math.hypot(point.x - x, point.y - y))
    const nearest = distances.indexOf(Math.min(...distances))
    let index = nearest
    if (distances[nearest] > near) {
      const next = added(points, x, y)
      if (!next) return
      change(next.points)
      index = next.index
    }
    event.currentTarget.setPointerCapture(event.pointerId)
    drag.current = { pointer: event.pointerId, index }
    setSelected(index)
  }
  const onPointerMove = (event: PointerEvent) => {
    if (drag.current?.pointer !== event.pointerId) return
    const { x, y } = place(event)
    change(moved(points, drag.current.index, x, y))
  }
  const onKeyDown = (index: number) => (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    const step = event.shiftKey ? LONG_STEP : 1
    const { x, y } = points[index]
    if (event.key === 'ArrowLeft') change(moved(points, index, x - step, y))
    else if (event.key === 'ArrowRight') change(moved(points, index, x + step, y))
    else if (event.key === 'ArrowUp') change(moved(points, index, x, y + step))
    else if (event.key === 'ArrowDown') change(moved(points, index, x, y - step))
    else if (event.key === 'Delete' || event.key === 'Backspace') return void (event.preventDefault(), remove(index))
    else return
    onSettle()
    event.preventDefault()
    event.stopPropagation()
  }

  return (
    <EditSection
      name={m.edit_curve()}
      changed={adjustments.curves !== undefined}
      onReset={() => {
        onAdjust({ ...adjustments, curves: undefined }, 'curves')
        onSettle()
        setSelected(0)
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <ToggleGroup
          aria-label={m.edit_curve_channel()}
          value={[name]}
          onValueChange={([picked]) => {
            const next = CURVES.find((curve) => curve === picked)
            if (next) setName(next)
            setSelected(0)
          }}
          spacing={0}
          size="sm"
        >
          {CURVES.map((curve) => (
            <ToggleGroupItem key={curve} value={curve} className={COLOURS[curve]}>
              {CURVE_NAMES[curve]()}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <div className="flex">
          <ActionButton label={m.edit_curve_add()} icon={PlusIcon} onClick={add} />
          <ActionButton
            label={m.edit_curve_remove()}
            shortcut="Delete"
            icon={Trash2Icon}
            onClick={() => remove(selected)}
          />
        </div>
      </div>
      <svg
        ref={area}
        viewBox={`0 0 ${CURVE_END} ${CURVE_END}`}
        className={cn(
          'mx-auto aspect-square w-full max-w-72 cursor-crosshair touch-none overflow-visible rounded-md bg-muted',
          disabled && 'pointer-events-none opacity-50',
          COLOURS[name],
        )}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onLostPointerCapture={() => {
          drag.current = undefined
          onSettle()
        }}
      >
        <path
          aria-hidden
          d={`M64 0V${CURVE_END}M128 0V${CURVE_END}M191 0V${CURVE_END}M0 64H${CURVE_END}M0 128H${CURVE_END}M0 191H${CURVE_END}M0 ${CURVE_END}L${CURVE_END} 0`}
          className="fill-none stroke-border"
          vectorEffect="non-scaling-stroke"
        />
        <polyline
          aria-hidden
          points={path}
          className="fill-none stroke-current stroke-2"
          vectorEffect="non-scaling-stroke"
        />
        {points.map(({ x, y }, index) => (
          <circle
            key={index}
            data-point={index}
            role="slider"
            tabIndex={disabled ? -1 : 0}
            aria-label={m.edit_curve_point({ number: index + 1 })}
            aria-valuemin={0}
            aria-valuemax={CURVE_END}
            aria-valuenow={Math.round(y)}
            aria-valuetext={m.edit_curve_position({ x: Math.round(x), y: Math.round(y) })}
            cx={x}
            cy={CURVE_END - y}
            r={index === selected ? 6 : 4.5}
            onFocus={() => setSelected(index)}
            onKeyDown={onKeyDown(index)}
            onDoubleClick={() => remove(index)}
            className="cursor-move fill-current stroke-background stroke-2 outline-none focus-visible:stroke-ring focus-visible:stroke-4"
          />
        ))}
      </svg>
      <p className="text-xs text-pretty text-muted-foreground">{m.edit_curve_hint()}</p>
    </EditSection>
  )
}
