import {
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react'

import { easeOutQuart } from '@/components/viewer/motion'
import { durationToken } from '@/lib/tokens'
import {
  CLOSE_UP,
  FIT,
  type Frame,
  glide,
  MAX_SCALE,
  pan,
  pinched,
  toggleAt,
  type View,
  zoomAt,
  zoomBy,
  zoomOfKey,
} from '@/lib/zoom'

/** From here on it is worth a zoom to see each pixel of the photo as one of the screen. */
const WORTH = 1.25
/** The most a turn of the wheel counts, so that one notch of a mouse does not count as a long pinch on a trackpad. */
const NOTCH = 25
const LINE = 16

/** How far a pointer may go and still only have pointed somewhere. */
const TAP = 5

const HOLD_KEY = ' '

type Change = (view: View, frame: Frame) => View

const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** Whether what the key goes to writes with it. */
const isWriting = ({ target }: KeyboardEvent) => target instanceof HTMLInputElement && target.type !== 'range'

/**
 * The zoom of the photo in an editor, whose own tools have the pointer first. Two fingers and Ctrl with the wheel zoom at
 * the pointer, the wheel alone moves an enlarged photo, a double click goes to where a pixel of the photo is one of the
 * screen, or back. What no tool takes moves it as well, and while the space bar is held over the photo all does.
 *
 * `frame` is the room for the photo, `margin` pixels inside of the stage; without one nothing zooms. `actual` is the scale
 * at which every pixel shows. `onTap` gets where in the stage a pointer that no tool takes went down and up again.
 */
export function useStageZoom(
  stage: RefObject<HTMLElement | null>,
  frame: Frame | undefined,
  margin: number,
  actual: number,
  onTap?: (point: { x: number; y: number }) => void,
) {
  const [wanted, setWanted] = useState(FIT)
  const [holds, setHolds] = useState(false)
  const view = frame ? wanted : FIT
  const closeUp = Math.min(actual < WORTH ? CLOSE_UP : actual, MAX_SCALE)
  const latest = useRef({ frame, view, margin })
  useEffect(() => {
    latest.current = { frame, view, margin }
  })
  const gliding = useRef(0)
  const fingers = useRef(new Map<number, { x: number; y: number }>())
  const pinches = useRef(false)
  const drag = useRef<{ pointer: number; x: number; y: number; from: { x: number; y: number } }>(undefined)
  const isOver = useRef(false)
  const holding = useRef<AbortController>(undefined)
  useEffect(
    () => () => {
      cancelAnimationFrame(gliding.current)
      holding.current?.abort()
    },
    [],
  )

  const change = useCallback((next: Change) => {
    const { frame: room } = latest.current
    if (!room) return
    cancelAnimationFrame(gliding.current)
    setWanted((current) => next(current, room))
  }, [])

  const glideTo = (next: Change) => {
    const { frame: room, view: from } = latest.current
    if (!room) return
    cancelAnimationFrame(gliding.current)
    const to = next(from, room)
    const duration = reducedMotion() ? 0 : durationToken('--duration-fade')
    if (duration === 0) {
      setWanted(to)
      return
    }
    let start: number | undefined
    const step = (now: number) => {
      start ??= now
      const part = Math.min((now - start) / duration, 1)
      setWanted(part === 1 ? to : glide(from, to, room, easeOutQuart(part)))
      if (part < 1) gliding.current = requestAnimationFrame(step)
    }
    gliding.current = requestAnimationFrame(step)
  }

  const at = useCallback(
    (event: { clientX: number; clientY: number }) => {
      const { left = 0, top = 0 } = stage.current?.getBoundingClientRect() ?? {}
      return { x: event.clientX - left - latest.current.margin, y: event.clientY - top - latest.current.margin }
    },
    [stage],
  )

  // Only an active listener keeps the wheel from zooming the page, and React's is passive.
  useEffect(() => {
    const element = stage.current
    if (!element) return
    const onWheel = (event: WheelEvent) => {
      if (!latest.current.frame) return
      event.preventDefault()
      const unit = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? LINE : 1
      const [x, y] = [event.deltaX * unit, event.deltaY * unit]
      if (event.ctrlKey || event.metaKey) {
        const point = at(event)
        const factor = Math.exp(-Math.min(Math.max(y, -NOTCH), NOTCH) / 100)
        change((current, room) => zoomAt(current, room, factor, point))
      } else change((current, room) => pan(current, room, -x, -y))
    }
    element.addEventListener('wheel', onWheel, { passive: false })
    return () => element.removeEventListener('wheel', onWheel)
  }, [stage, at, change])

  const letGo = (event: PointerEvent) => {
    fingers.current.delete(event.pointerId)
    if (fingers.current.size === 0) pinches.current = false
    if (drag.current?.pointer === event.pointerId) drag.current = undefined
  }

  return {
    view,
    /** Whether the photo follows the pointer wherever that is, instead of a tool. */
    holds,
    by: (factor: number) => glideTo((current, room) => zoomBy(current, room, factor)),
    reset: () => glideTo(() => FIT),
    /** Takes the zoom keys; says whether it took the key. */
    onKey: (event: KeyboardEvent) => {
      const next = zoomOfKey(event, closeUp)
      if (!next || !latest.current.frame) return false
      glideTo(next)
      return true
    },
    /**
     * Takes the space bar while the pointer is over the photo, before what has the focus: that is often a button that was
     * clicked last. Says whether it took the key.
     */
    onHoldKey: (event: KeyboardEvent) => {
      if (event.key !== HOLD_KEY || !isOver.current || !latest.current.frame || isWriting(event)) return false
      if (event.repeat) return true
      holding.current?.abort()
      const listener = new AbortController()
      holding.current = listener
      const end = () => {
        listener.abort()
        setHolds(false)
      }
      const options = { signal: listener.signal, capture: true }
      window.addEventListener(
        'keyup',
        (up) => {
          if (up.key !== HOLD_KEY) return
          // It would click the button that has the focus.
          up.preventDefault()
          end()
        },
        options,
      )
      window.addEventListener('blur', end, options)
      setHolds(true)
      return true
    },
    /** The keys are for what the focus went to, until the pointer moves over the photo again. */
    onFocus: ({ target, currentTarget }: FocusEvent) => {
      if (target !== currentTarget && !stage.current?.contains(target)) isOver.current = false
    },
    stage: {
      onPointerEnter: () => {
        isOver.current = true
      },
      onPointerLeave: () => {
        isOver.current = false
      },
      onPointerDownCapture: (event: PointerEvent) => {
        if (event.pointerType !== 'touch' || !frame) return
        fingers.current.set(event.pointerId, at(event))
        if (fingers.current.size < 2) return
        // Two are never for a tool: what the first one began is taken from it.
        event.stopPropagation()
        if (pinches.current) return
        pinches.current = true
        drag.current = undefined
        for (const finger of fingers.current.keys()) event.currentTarget.setPointerCapture(finger)
      },
      onPointerDown: (event: PointerEvent) => {
        if (!frame || event.button !== 0 || drag.current) return
        event.currentTarget.setPointerCapture(event.pointerId)
        const from = at(event)
        drag.current = { pointer: event.pointerId, ...from, from }
      },
      onPointerMove: (event: PointerEvent) => {
        isOver.current = true
        const point = at(event)
        const before = fingers.current.get(event.pointerId)
        if (before) fingers.current.set(event.pointerId, point)
        if (pinches.current) {
          const other = [...fingers.current].find(([id]) => id !== event.pointerId)?.[1]
          if (!before || !other) return
          const apart = Math.hypot(before.x - other.x, before.y - other.y)
          if (apart === 0) return
          const factor = Math.hypot(point.x - other.x, point.y - other.y) / apart
          const middle = { x: (before.x + other.x) / 2, y: (before.y + other.y) / 2 }
          // The middle moves by half of what the finger did, and the photo with it.
          const way = { x: (point.x - before.x) / 2, y: (point.y - before.y) / 2 }
          change((current, room) => pinched(current, room, middle, factor, way))
        } else if (drag.current?.pointer === event.pointerId) {
          const { x, y } = drag.current
          drag.current = { ...drag.current, ...point }
          change((current, room) => pan(current, room, point.x - x, point.y - y))
        }
      },
      onPointerUp: (event: PointerEvent) => {
        const { pointer, from } = drag.current ?? {}
        const { x, y } = at(event)
        if (from && pointer === event.pointerId && Math.hypot(x - from.x, y - from.y) < TAP)
          onTap?.({ x: x + margin, y: y + margin })
        letGo(event)
      },
      onPointerCancel: letGo,
      onDoubleClick: (event: MouseEvent) => {
        const point = at(event)
        glideTo((current, room) => toggleAt(current, room, point, closeUp))
      },
    },
  }
}
