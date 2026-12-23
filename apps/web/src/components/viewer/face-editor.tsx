import { cn } from 'cn'
import { type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useId, useRef, useState } from 'react'

import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import type { AssetFace, FacePlace } from '@/lib/api/schema.gen'
import {
  type Corner,
  frameAt,
  frameBetween,
  frameInMiddle,
  growFrame,
  moveFrame,
  type Point,
  resizeFrame,
} from '@/lib/face-frame'
import { onPhoto } from '@/lib/face-tags'
import { m } from '@/paraglide/messages'

import type { ShownPhoto } from './face-tags'
import { TAP_SLOP } from './gestures'
import { GLASS } from './toolbar-button'

/** How far one press of an arrow key moves the frame or its sides, in CSS pixels. */
const KEY_STEP = 8
/** The room the bar takes at the foot of the stage, and at the top when the frame is under it. */
const BAR = 120

const CORNERS: { corner: Corner; className: string }[] = [
  { corner: { x: 'left', y: 'top' }, className: '-top-6 -left-6 cursor-nwse-resize' },
  { corner: { x: 'right', y: 'top' }, className: '-top-6 -right-6 cursor-nesw-resize' },
  { corner: { x: 'left', y: 'bottom' }, className: '-bottom-6 -left-6 cursor-nesw-resize' },
  { corner: { x: 'right', y: 'bottom' }, className: '-right-6 -bottom-6 cursor-nwse-resize' },
]

const ARROWS: Record<string, Point | undefined> = {
  ArrowLeft: { x: -1, y: 0 },
  ArrowRight: { x: 1, y: 0 },
  ArrowUp: { x: 0, y: -1 },
  ArrowDown: { x: 0, y: 1 },
}

/** What a pointer does with the frame that was at `before` when it went down at `from`. */
interface Gesture {
  pointerId: number
  from: Point
  does: 'draw' | 'move' | Corner
  before: FacePlace | undefined
  moved: boolean
}

const percent = (part: number) => Math.round(part * 100)

/**
 * Draws a frame around a face, or adjusts the one it `start`s with: a tap puts one down, a drag draws one, dragging
 * the frame or its corners changes it, and the keyboard does all of it as well. Two fingers still zoom the photo.
 */
export function FaceEditor({
  shown,
  faces,
  start,
  submit,
  pending = false,
  onSubmit,
  onCancel,
}: {
  shown: ShownPhoto
  /** The other faces, to see who is there already. */
  faces: readonly AssetFace[]
  start?: FacePlace
  submit: string
  pending?: boolean
  onSubmit: (place: FacePlace) => void
  onCancel: () => void
}) {
  const [place, setPlace] = useState(start)
  const area = useRef<HTMLDivElement>(null)
  const gesture = useRef<Gesture>(undefined)
  const touching = useRef(new Set<number>())
  const keysId = useId()
  const { photo, stage } = shown
  useEffect(() => area.current?.focus(), [])

  const at = (event: PointerEvent): Point => {
    const rect = area.current?.getBoundingClientRect()
    return { x: event.clientX - (rect?.left ?? 0), y: event.clientY - (rect?.top ?? 0) }
  }

  const onPointerDown = (event: PointerEvent<HTMLElement>) => {
    if (pending || (event.pointerType === 'mouse' && event.button !== 0)) return
    touching.current.add(event.pointerId)
    if (touching.current.size > 1) {
      // A second finger zooms; what the first began with the frame is taken back.
      if (gesture.current) setPlace(gesture.current.before)
      gesture.current = undefined
      return
    }
    event.currentTarget.setPointerCapture(event.pointerId)
    const target = event.target instanceof Element ? event.target : undefined
    const handle = target?.closest<HTMLElement>('[data-corner]')?.dataset.corner
    gesture.current = {
      pointerId: event.pointerId,
      from: at(event),
      does:
        CORNERS.find(({ corner }) => cornerName(corner) === handle)?.corner ??
        (target?.closest('[data-face-frame]') ? 'move' : 'draw'),
      before: place,
      moved: false,
    }
  }

  const onPointerMove = (event: PointerEvent) => {
    const current = gesture.current
    if (current?.pointerId !== event.pointerId) return
    const to = at(event)
    const [dx, dy] = [to.x - current.from.x, to.y - current.from.y]
    if (!current.moved && Math.hypot(dx, dy) < TAP_SLOP) return
    current.moved = true
    if (current.does === 'draw') setPlace(frameBetween(current.from, to, photo))
    else if (current.before)
      setPlace(
        current.does === 'move'
          ? moveFrame(current.before, dx, dy, photo)
          : resizeFrame(current.before, current.does, dx, dy, photo),
      )
  }

  const onPointerEnd = (event: PointerEvent, lifted: boolean) => {
    touching.current.delete(event.pointerId)
    const current = gesture.current
    if (current?.pointerId !== event.pointerId) return
    gesture.current = undefined
    if (!lifted) setPlace(current.before)
    else if (current.does === 'draw' && !current.moved) setPlace(frameAt(current.from, photo))
  }

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    const arrow = ARROWS[event.key]
    if (event.key === 'Enter' || event.key === ' ') {
      if (!place) setPlace(frameInMiddle(photo, { left: 0, top: 0, ...stage }))
      else if (!pending) onSubmit(place)
    } else if (arrow && place && !pending) {
      const [dx, dy] = [arrow.x * KEY_STEP, arrow.y * KEY_STEP]
      setPlace(event.shiftKey ? growFrame(place, dx, dy, photo) : moveFrame(place, dx, dy, photo))
    } else return
    event.preventDefault()
  }

  const frame = place && onPhoto(place, photo)
  const underBar = frame !== undefined && frame.top + frame.height > stage.height - BAR && frame.top > BAR
  return (
    <div className="absolute inset-0 overflow-hidden">
      <div
        ref={area}
        role="application"
        tabIndex={0}
        aria-label={m.face_editor()}
        aria-describedby={keysId}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={(event) => onPointerEnd(event, true)}
        onPointerCancel={(event) => onPointerEnd(event, false)}
        onKeyDown={onKeyDown}
        className="absolute inset-0 cursor-crosshair touch-none outline-none focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-inset"
      >
        {!frame && <div className="absolute inset-0 bg-scrim/40" />}
        {faces.map((face) => (
          <span
            key={face.id}
            aria-hidden
            style={onPhoto(face, photo)}
            className="pointer-events-none absolute rounded-lg border border-dashed border-scrim-foreground/70"
          />
        ))}
        {frame && (
          <div
            data-face-frame
            style={frame}
            className="absolute cursor-move rounded-lg border-2 border-scrim-foreground ring-[200vmax] ring-scrim"
          >
            {CORNERS.map(({ corner, className }) => (
              <span
                key={cornerName(corner)}
                data-corner={cornerName(corner)}
                className={cn('absolute flex size-11 items-center justify-center', className)}
              >
                <span className="size-3 rounded-full bg-scrim-foreground shadow" />
              </span>
            ))}
          </div>
        )}
      </div>
      <p id={keysId} className="sr-only">
        {m.face_editor_keys()}
      </p>
      <p role="status" className="sr-only">
        {place &&
          m.face_editor_place({
            left: percent(place.left),
            top: percent(place.top),
            width: percent(place.width),
            height: percent(place.height),
          })}
      </p>
      <Bar className={underBar ? 'top-3' : 'bottom-3'}>
        <p className="px-2 text-sm text-balance">{place ? m.face_editor_adjust() : m.face_editor_add()}</p>
        <div className="flex gap-2">
          <Button variant="outline" disabled={pending} onClick={onCancel}>
            {m.ui_cancel()}
          </Button>
          <Button disabled={!place || pending} onClick={() => place && onSubmit(place)}>
            {pending && <Spinner data-icon="inline-start" />}
            {submit}
          </Button>
        </div>
      </Bar>
    </div>
  )
}

const cornerName = ({ x, y }: Corner) => `${y}-${x}`

function Bar({ className, children }: { className: string; children: ReactNode }) {
  return (
    <div className={cn('pointer-events-none absolute inset-x-3 flex justify-center', className)}>
      <div
        className={`${GLASS} pointer-events-auto flex max-w-full flex-wrap items-center justify-center gap-x-4 gap-y-2 rounded-3xl p-2`}
      >
        {children}
      </div>
    </div>
  )
}
