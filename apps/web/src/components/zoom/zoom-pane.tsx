import {
  type Dispatch,
  type PointerEvent,
  type SetStateAction,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react'

import { Spinner } from '@/components/ui/spinner'
import type { Size } from '@/lib/photo-edit'
import { type PhotoFile, useReadable } from '@/lib/readable'
import {
  type Frame,
  type View,
  actualScale,
  clamp,
  closeUpOf,
  needsOriginal,
  pan,
  placement,
  previewWidth,
  toggleAt,
  zoomAt,
} from '@/lib/zoom'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { type Load, Resolution, type Withheld } from './resolution'

/** What a pane shows of a photo. */
export interface PanePicture {
  /** Stands in until the preview has loaded. */
  thumbnail?: string
  preview: string
  thumbhash?: string | null
  /** The size of the photo itself, 0 while it is unknown. */
  pixels: Size
  /** The photo at its full size. */
  full?: PhotoFile
}

/**
 * One photo of a comparison, zoomed and panned by the view it shares with the other panes: the wheel or a pinch
 * zooms at the pointer, dragging pans, a double click goes to actual pixels and back. The preview shows first; once
 * the view shows more pixels than it has, the photo at full size takes over. Where the shared view would show more than
 * this photo has at an edge, it stops there.
 */
export function ZoomPane({
  picture,
  view: shared,
  setView: setShared,
  withheld,
  onFrame,
  label,
}: {
  picture: PanePicture
  view: View
  setView: Dispatch<SetStateAction<View>>
  /** Why it stays with the preview, and lets go of the photo at full size. */
  withheld?: Withheld
  /** Tells the pane's size, which the zoom keys need. */
  onFrame?: (frame: Frame) => void
  label: string
}) {
  const pane = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [thumbnail, setThumbnail] = useState<Load>('loading')
  const [preview, setPreview] = useState<Load>('loading')
  const [full, setFull] = useState<Load>('idle')
  const pointers = useRef(new Map<number, { x: number; y: number }>())

  const { pixels } = picture
  const frame: Frame = { ...size, aspect: pixels.width > 0 && pixels.height > 0 ? pixels.width / pixels.height : 1 }
  const frameRef = useRef(frame)
  useLayoutEffect(() => {
    frameRef.current = frame
  })
  const devicePixelRatio = window.devicePixelRatio || 1
  const view = clamp(shared, frame)
  const setView = useCallback(
    (change: (view: View) => View) => setShared((current) => change(clamp(current, frameRef.current))),
    [setShared],
  )

  useEffect(() => {
    const element = pane.current
    if (!element) return
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setSize({ width: entry.contentRect.width, height: entry.contentRect.height })
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  useEffect(() => {
    if (size.width > 0) onFrame?.(frameRef.current)
  }, [size, onFrame])

  // A wheel listener has to be active to keep the page from scrolling, which React's is not.
  useEffect(() => {
    const element = pane.current
    if (!element) return
    const onWheel = (event: WheelEvent) => {
      event.preventDefault()
      const rect = element.getBoundingClientRect()
      const lines = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16 : 1
      // A pinch on a trackpad arrives as a wheel with Ctrl and small steps.
      const factor = Math.exp(-event.deltaY * lines * (event.ctrlKey ? 0.01 : 0.002))
      const point = { x: event.clientX - rect.left, y: event.clientY - rect.top }
      setView((current) => zoomAt(current, frameRef.current, factor, point))
    }
    element.addEventListener('wheel', onWheel, { passive: false })
    return () => element.removeEventListener('wheel', onWheel)
  }, [setView])

  const detailed = needsOriginal(view, frame, pixels, devicePixelRatio)
  // Once asked for, it stays, so zooming back out and in again does not load it twice.
  if (withheld && full !== 'idle') setFull('idle')
  if (detailed && picture.full && !withheld && full === 'idle') setFull('loading')

  const readable = useReadable(picture.full, full !== 'idle')
  if (readable.failed && full === 'loading') setFull('failed')

  const at = (event: { clientX: number; clientY: number }) => {
    const rect = pane.current?.getBoundingClientRect()
    return { x: event.clientX - (rect?.left ?? 0), y: event.clientY - (rect?.top ?? 0) }
  }
  const onPointerDown = (event: PointerEvent) => {
    if (event.button !== 0) return
    event.currentTarget.setPointerCapture(event.pointerId)
    pointers.current.set(event.pointerId, at(event))
  }
  const onPointerMove = (event: PointerEvent) => {
    const previous = pointers.current.get(event.pointerId)
    if (!previous) return
    const point = at(event)
    const other = [...pointers.current].find(([id]) => id !== event.pointerId)?.[1]
    pointers.current.set(event.pointerId, point)
    if (other) {
      const before = Math.hypot(previous.x - other.x, previous.y - other.y)
      const after = Math.hypot(point.x - other.x, point.y - other.y)
      const middle = { x: (point.x + other.x) / 2, y: (point.y + other.y) / 2 }
      if (before > 0) setView((current) => zoomAt(current, frameRef.current, after / before, middle))
    } else {
      setView((current) => pan(current, frameRef.current, point.x - previous.x, point.y - previous.y))
    }
  }
  const onPointerEnd = (event: PointerEvent) => {
    pointers.current.delete(event.pointerId)
  }
  const onDoubleClick = (event: { clientX: number; clientY: number }) => {
    const point = at(event)
    const actual = actualScale(frameRef.current, pixels.width, devicePixelRatio)
    setView((current) => toggleAt(current, frameRef.current, point, closeUpOf(actual)))
  }

  const box = placement(view, frame)
  const sourceWidth = full === 'loaded' ? pixels.width : previewWidth(pixels.width, pixels.height)
  const blocky = sourceWidth > 0 && (box.width * devicePixelRatio) / sourceWidth >= 3
  const placeholder = picture.thumbhash ? thumbhashUrl(picture.thumbhash) : undefined
  const image = 'absolute inset-0 size-full'

  return (
    <div
      ref={pane}
      role="img"
      aria-label={label}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerEnd}
      onPointerCancel={onPointerEnd}
      onDoubleClick={onDoubleClick}
      data-zoomed={view.scale > 1 ? '' : undefined}
      className="relative size-full touch-none overflow-hidden select-none data-[zoomed]:cursor-grab data-[zoomed]:active:cursor-grabbing"
    >
      <div
        // A layer of its own is only moved while panning; else every photo is painted anew for each step.
        className="absolute top-0 left-0 bg-contain bg-center bg-no-repeat will-change-transform"
        style={{
          width: box.width,
          height: box.height,
          transform: `translate(${box.left}px, ${box.top}px)`,
          backgroundImage: placeholder ? `url(${placeholder})` : undefined,
          imageRendering: blocky ? 'pixelated' : undefined,
        }}
      >
        {picture.thumbnail && thumbnail !== 'failed' && preview !== 'loaded' && (
          <img
            src={picture.thumbnail}
            alt=""
            draggable={false}
            onLoad={() => setThumbnail('loaded')}
            onError={() => setThumbnail('failed')}
            className={image}
          />
        )}
        {preview !== 'failed' && full !== 'loaded' && (
          <img
            src={picture.preview}
            alt=""
            draggable={false}
            onLoad={() => setPreview('loaded')}
            onError={() => setPreview('failed')}
            className={image}
          />
        )}
        {readable.url && full !== 'idle' && full !== 'failed' && (
          <img
            src={readable.url}
            alt=""
            draggable={false}
            decoding="async"
            // A large photo paints blank until decoded; the preview stays under it until then.
            onLoad={(event) => {
              // Unless it was let go of meanwhile.
              const show = () => setFull((current) => (current === 'loading' ? 'loaded' : current))
              void event.currentTarget.decode().then(show, show)
            }}
            onError={() => setFull('failed')}
            className={image}
          />
        )}
      </div>
      {preview === 'loading' && thumbnail !== 'loaded' && (
        <div className="absolute inset-0 flex items-center justify-center">
          <Spinner className="size-6 text-muted-foreground" />
        </div>
      )}
      {preview === 'failed' && (thumbnail === 'failed' || !picture.thumbnail) && (
        <p className="absolute inset-0 flex items-center justify-center text-muted-foreground">
          {m.viewer_preview_unavailable()}
        </p>
      )}
      <Resolution
        state={detailed ? (withheld ?? (picture.full ? full : 'unsupported')) : full === 'loaded' ? 'loaded' : 'idle'}
      />
    </div>
  )
}
