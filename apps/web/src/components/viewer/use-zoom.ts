import {
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react'

import { FIT, type Frame, pan, STEP, toggleAt, type View, zoomAt, zoomBy } from '@/lib/zoom'

interface Zoom {
  assetId: string
  view: View
  /** Whether the change eases in, as one from a key or a double click does, rather than following a gesture. */
  eased: boolean
  /** Whether it is the view of the photo's other picture. */
  other: boolean
  /** The view of the picture before, and the one it became, which goes back to it exactly unless moved since. */
  left?: { from: View; to: View }
}

/** Another picture of the same photo, such as its original, which shows the same part of it. */
export interface OtherPicture {
  shown: boolean
  /** The view of the other picture that shows what `view` shows of the edited one, or the other way round. */
  convert: (view: View, toOther: boolean) => View
}

/**
 * The zoom of a photo in the stage: the wheel zooms at the pointer, a pinch with two fingers or on a trackpad too, a
 * double click or tap goes close up and back, a drag pans while zoomed, and `+`, `-` and `0` zoom at the centre and
 * back to fitting. Each asset starts fitting; `frame` is the stage and the photo's proportions, `undefined` while
 * they are unknown or the asset cannot zoom. The stage is there once `present`. While something `drawsOn` the photo,
 * a single pointer is its own, and only two fingers move the photo. Switching to the photo's `other` picture keeps the
 * part of it that shows.
 */
export function useZoom(
  stage: RefObject<HTMLElement | null>,
  present: boolean,
  assetId: string,
  frame: Frame | undefined,
  drawsOn = false,
  other?: OtherPicture,
) {
  const [zoom, setZoom] = useState<Zoom>({ assetId, view: FIT, eased: false, other: false })
  const view = zoom.assetId === assetId && frame ? zoom.view : FIT
  const onOther = other?.shown ?? false
  if (zoom.assetId === assetId && zoom.other !== onOther) {
    const to = zoom.left?.to === zoom.view ? zoom.left.from : (other?.convert(zoom.view, onOther) ?? FIT)
    setZoom({ assetId, view: to, eased: false, other: onOther, left: { from: zoom.view, to } })
  }
  const latest = useRef({ assetId, frame, onOther })
  useEffect(() => {
    latest.current = { assetId, frame, onOther }
  })
  const pointers = useRef(new Map<number, { x: number; y: number }>())
  const lastPointer = useRef('')

  const change = useCallback((next: (view: View, frame: Frame) => View, eased: boolean) => {
    const { assetId: shown, frame: current, onOther: other } = latest.current
    if (!current) return
    setZoom((zoomed) => ({
      ...(zoomed.assetId === shown && { left: zoomed.left }),
      assetId: shown,
      view: next(zoomed.assetId === shown ? zoomed.view : FIT, current),
      eased,
      other,
    }))
  }, [])

  const at = useCallback(
    (event: { clientX: number; clientY: number }) => {
      const rect = stage.current?.getBoundingClientRect()
      return { x: event.clientX - (rect?.left ?? 0), y: event.clientY - (rect?.top ?? 0) }
    },
    [stage],
  )

  // Only an active listener keeps the wheel from scrolling the page, and React's is passive.
  useEffect(() => {
    const element = stage.current
    if (!element) return
    const onWheel = (event: WheelEvent) => {
      if (!latest.current.frame) return
      event.preventDefault()
      const lines = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16 : 1
      // A pinch on a trackpad arrives as a wheel with Ctrl and small steps.
      const factor = Math.exp(-event.deltaY * lines * (event.ctrlKey ? 0.01 : 0.002))
      const point = at(event)
      change((current, frame) => zoomAt(current, frame, factor, point), false)
    }
    element.addEventListener('wheel', onWheel, { passive: false })
    return () => element.removeEventListener('wheel', onWheel)
  }, [stage, present, at, change])

  const toggle = (client: { clientX: number; clientY: number }) => {
    const point = at(client)
    change((current, frame) => toggleAt(current, frame, point), true)
  }

  return {
    view,
    zoomed: view.scale > 1,
    eased: zoom.assetId === assetId && zoom.eased,
    /** A double tap there. */
    toggle,
    /** Eases back to fitting. */
    reset: () => change(() => FIT, true),
    onDoubleClick: (event: MouseEvent) => {
      // Two taps also arrive as a double click; the double tap is told apart from them on its own.
      if (latest.current.frame && lastPointer.current !== 'touch') toggle(event)
    },
    /** Takes the zoom keys; says whether it took the key. */
    onKey: (event: KeyboardEvent) => {
      if (!latest.current.frame) return false
      if (event.key === '+' || event.key === '=') change((current, frame) => zoomBy(current, frame, STEP), true)
      else if (event.key === '-') change((current, frame) => zoomBy(current, frame, 1 / STEP), true)
      else if (event.key === '0') change(() => FIT, true)
      else return false
      return true
    },
    onPointerDown: (event: PointerEvent) => {
      lastPointer.current = event.pointerType
      if (!latest.current.frame || (event.pointerType === 'mouse' && event.button !== 0)) return
      // A held pointer clicks the stage, not a button on it, such as the name of somebody; a finger there still zooms.
      const onButton = event.target instanceof Element && event.target.closest('button, a') !== null
      if (onButton && event.pointerType !== 'touch') return
      // Held, its end comes to the stage, even once what it went down on is gone.
      if (!onButton && !drawsOn) event.currentTarget.setPointerCapture(event.pointerId)
      pointers.current.set(event.pointerId, at(event))
    },
    onPointerMove: (event: PointerEvent) => {
      const previous = pointers.current.get(event.pointerId)
      if (!previous) return
      const point = at(event)
      const other = [...pointers.current].find(([id]) => id !== event.pointerId)?.[1]
      pointers.current.set(event.pointerId, point)
      if (other) {
        const before = Math.hypot(previous.x - other.x, previous.y - other.y)
        const after = Math.hypot(point.x - other.x, point.y - other.y)
        const middle = { x: (point.x + other.x) / 2, y: (point.y + other.y) / 2 }
        // The middle moves by half of what the finger did, and the photo with it.
        if (before > 0)
          change(
            (current, frame) =>
              pan(
                zoomAt(current, frame, after / before, middle),
                frame,
                (point.x - previous.x) / 2,
                (point.y - previous.y) / 2,
              ),
            false,
          )
      } else if (view.scale > 1 && !drawsOn) {
        change((current, frame) => pan(current, frame, point.x - previous.x, point.y - previous.y), false)
      }
    },
    /** At the end of a pointer, or once the stage no longer holds it. */
    onPointerEnd: (event: PointerEvent) => {
      pointers.current.delete(event.pointerId)
    },
  }
}
