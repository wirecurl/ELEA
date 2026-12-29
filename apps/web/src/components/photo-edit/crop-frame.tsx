import { cn } from 'cn'
import { type KeyboardEvent, type PointerEvent, useRef } from 'react'

import { cropOf, type Draft, dragged, type Grip, moved, type Size, turnedSize } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { useLetGo } from './use-let-go'

/** How far an arrow key goes, in parts of the photo, and with Shift. */
export const STEP = 0.01
export const LONG_STEP = 0.1

type Side = 'left' | 'top' | 'right' | 'bottom'

/** Wide enough for a finger, half of it outside the crop. */
const SIDES: { side: Side; grip: Grip; label: () => string; area: string; bar: string }[] = [
  {
    side: 'left',
    grip: { x: -1, y: 0 },
    label: m.edit_side_left,
    area: 'inset-y-5 -left-5 w-10 cursor-ew-resize',
    bar: 'h-8 w-1',
  },
  {
    side: 'top',
    grip: { x: 0, y: -1 },
    label: m.edit_side_top,
    area: 'inset-x-5 -top-5 h-10 cursor-ns-resize',
    bar: 'h-1 w-8',
  },
  {
    side: 'right',
    grip: { x: 1, y: 0 },
    label: m.edit_side_right,
    area: 'inset-y-5 -right-5 w-10 cursor-ew-resize',
    bar: 'h-8 w-1',
  },
  {
    side: 'bottom',
    grip: { x: 0, y: 1 },
    label: m.edit_side_bottom,
    area: 'inset-x-5 -bottom-5 h-10 cursor-ns-resize',
    bar: 'h-1 w-8',
  },
]

/** The sides do by keyboard what these do with a pointer. */
const CORNERS: { grip: Grip; area: string; mark: string }[] = [
  {
    grip: { x: -1, y: -1 },
    area: '-top-5 -left-5 cursor-nwse-resize',
    mark: 'top-4 left-4 border-t-4 border-l-4',
  },
  {
    grip: { x: 1, y: -1 },
    area: '-top-5 -right-5 cursor-nesw-resize',
    mark: 'top-4 right-4 border-t-4 border-r-4',
  },
  {
    grip: { x: 1, y: 1 },
    area: '-right-5 -bottom-5 cursor-nwse-resize',
    mark: 'right-4 bottom-4 border-r-4 border-b-4',
  },
  {
    grip: { x: -1, y: 1 },
    area: '-bottom-5 -left-5 cursor-nesw-resize',
    mark: 'bottom-4 left-4 border-b-4 border-l-4',
  },
]

/** Where an arrow key goes, as steps to the right and down. */
export const ARROWS = new Map<string, readonly [number, number]>([
  ['ArrowLeft', [-1, 0]],
  ['ArrowRight', [1, 0]],
  ['ArrowUp', [0, -1]],
  ['ArrowDown', [0, 1]],
])

const percent = (part: number) => Math.round(part * 100)

/**
 * The crop over the photo, which lies in an element of the turned photo's size times `scale`. It is moved and its sides
 * and corners are dragged; by keyboard, the crop and each side take the arrow keys.
 */
export function CropFrame({
  draft,
  size,
  scale,
  onChange,
  onSettle,
}: {
  draft: Draft
  size: Size
  scale: number
  onChange: (draft: Draft) => void
  /** Follows the last change of a drag, and every other change. */
  onSettle: () => void
}) {
  const drag = useRef<{ pointer: number; x: number; y: number; draft: Draft }>(undefined)
  useLetGo(() => {
    drag.current = undefined
  })
  const frame = turnedSize(size, draft.quarterTurns)
  const crop = cropOf(draft, size)
  const change = (from: Draft, grip: Grip | undefined, x: number, y: number) =>
    onChange(grip ? dragged(from, size, grip, x, y) : moved(from, size, x, y))

  /** Follows the pointer from where it went down, so what it lost at an edge comes back with it. */
  const pointer = (grip?: Grip) => ({
    onPointerDown: (event: PointerEvent) => {
      if (event.button !== 0 || drag.current) return
      event.stopPropagation()
      event.currentTarget.setPointerCapture(event.pointerId)
      drag.current = { pointer: event.pointerId, x: event.clientX, y: event.clientY, draft }
    },
    onPointerMove: (event: PointerEvent) => {
      const start = drag.current
      if (start?.pointer !== event.pointerId) return
      change(start.draft, grip, (event.clientX - start.x) / scale, (event.clientY - start.y) / scale)
    },
    onLostPointerCapture: () => {
      drag.current = undefined
      onSettle()
    },
  })
  const keys = (grip?: Grip) => (event: KeyboardEvent) => {
    const arrow = ARROWS.get(event.key)
    if (!arrow || event.altKey || event.ctrlKey || event.metaKey) return
    event.preventDefault()
    event.stopPropagation()
    const step = event.shiftKey ? LONG_STEP : STEP
    change(draft, grip, arrow[0] * step * frame.width, arrow[1] * step * frame.height)
    onSettle()
  }

  const [left, top] = [crop.left / frame.width, crop.top / frame.height]
  const position = {
    left: percent(left),
    top: percent(top),
    right: percent(left + crop.width / frame.width),
    bottom: percent(top + crop.height / frame.height),
  }

  return (
    <div
      className="absolute shadow-[0_0_0_200vmax_var(--scrim)]"
      style={{
        left: crop.left * scale,
        top: crop.top * scale,
        width: crop.width * scale,
        height: crop.height * scale,
      }}
    >
      <div
        role="slider"
        tabIndex={0}
        aria-label={m.edit_crop()}
        aria-roledescription={m.edit_crop_role()}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={position.left}
        aria-valuetext={m.edit_crop_position({ left: position.left, top: position.top })}
        onKeyDown={keys()}
        {...pointer()}
        className="absolute inset-0 grid cursor-move touch-none grid-cols-3 grid-rows-3 border border-scrim-foreground outline-none focus-visible:ring-3 focus-visible:ring-ring"
      >
        {Array.from({ length: 9 }, (_, index) => (
          <span
            key={index}
            aria-hidden
            className={cn('border-scrim-foreground/40', index % 3 < 2 && 'border-r', index < 6 && 'border-b')}
          />
        ))}
      </div>
      {SIDES.map(({ side, grip, label, area, bar }) => (
        <div
          key={side}
          role="slider"
          tabIndex={0}
          aria-label={label()}
          aria-orientation={grip.x === 0 ? 'vertical' : 'horizontal'}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={position[side]}
          aria-valuetext={m.edit_percent({ percent: position[side] })}
          onKeyDown={keys(grip)}
          {...pointer(grip)}
          className={cn('group/side absolute flex touch-none items-center justify-center outline-none', area)}
        >
          <span
            aria-hidden
            className={cn(
              'rounded-full bg-scrim-foreground shadow group-focus-visible/side:ring-3 group-focus-visible/side:ring-ring',
              bar,
            )}
          />
        </div>
      ))}
      {CORNERS.map(({ grip, area, mark }) => (
        <div key={mark} aria-hidden {...pointer(grip)} className={cn('absolute size-10 touch-none', area)}>
          <span className={cn('absolute size-5 border-scrim-foreground drop-shadow', mark)} />
        </div>
      ))}
    </div>
  )
}
