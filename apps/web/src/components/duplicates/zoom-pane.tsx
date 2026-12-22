import {
  type Dispatch,
  type PointerEvent,
  type SetStateAction,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react'

import { Spinner } from '@/components/ui/spinner'
import { originalUrl, previewUrl, thumbnailUrl } from '@/lib/api/endpoints'
import type { DuplicateAsset } from '@/lib/api/schema.gen'
import {
  FIT,
  type Frame,
  type View,
  actualScale,
  needsOriginal,
  pan,
  placement,
  previewWidth,
  zoomAt,
} from '@/lib/duplicates/zoom'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

/** Formats every browser decodes in an `<img>`; HEIC and RAW files stay at their preview. */
const DECODED = new Set(['image/jpeg', 'image/png', 'image/webp', 'image/avif', 'image/gif'])

type Load = 'idle' | 'loading' | 'loaded' | 'failed'

/**
 * One photo of the comparison, zoomed and panned by the view it shares with the other pane: the wheel or a pinch
 * zooms at the pointer, dragging pans, a double click goes to actual pixels and back. The preview shows first; once
 * the view shows more pixels than it has, the original takes over when the browser decodes it.
 */
export function ZoomPane({
  asset,
  view,
  setView,
  onFrame,
  label,
}: {
  asset: DuplicateAsset
  view: View
  setView: Dispatch<SetStateAction<View>>
  /** Tells the pane's size, which the zoom keys need. */
  onFrame?: (frame: Frame) => void
  label: string
}) {
  const pane = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [thumbnail, setThumbnail] = useState<Load>('loading')
  const [preview, setPreview] = useState<Load>('loading')
  const [original, setOriginal] = useState<Load>('idle')
  const pointers = useRef(new Map<number, { x: number; y: number }>())

  const pixels = {
    width: asset.shown.width ?? asset.width ?? 0,
    height: asset.shown.height ?? asset.height ?? 0,
  }
  const frame: Frame = { ...size, aspect: pixels.width > 0 && pixels.height > 0 ? pixels.width / pixels.height : 1 }
  const frameRef = useRef(frame)
  useLayoutEffect(() => {
    frameRef.current = frame
  })
  const devicePixelRatio = window.devicePixelRatio || 1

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

  const decodable = Boolean(asset.shown.mimeType && DECODED.has(asset.shown.mimeType))
  const detailed = needsOriginal(view, frame, pixels, devicePixelRatio)
  // Once asked for, the original stays, so zooming back out and in again does not load it twice.
  if (detailed && decodable && original === 'idle') setOriginal('loading')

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
    setView((current) =>
      current.scale > 1 ? FIT : zoomAt(current, frameRef.current, Math.max(2, actual) / current.scale, point),
    )
  }

  const box = placement(view, frame)
  const sourceWidth = original === 'loaded' ? pixels.width : previewWidth(pixels.width, pixels.height)
  const blocky = sourceWidth > 0 && (box.width * devicePixelRatio) / sourceWidth >= 3
  const placeholder = asset.thumbhash ? thumbhashUrl(asset.thumbhash) : undefined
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
        className="absolute top-0 left-0 bg-contain bg-center bg-no-repeat"
        style={{
          width: box.width,
          height: box.height,
          transform: `translate(${box.left}px, ${box.top}px)`,
          backgroundImage: placeholder ? `url(${placeholder})` : undefined,
          imageRendering: blocky ? 'pixelated' : undefined,
        }}
      >
        {thumbnail !== 'failed' && preview !== 'loaded' && (
          <img
            src={thumbnailUrl(asset.id)}
            alt=""
            draggable={false}
            onLoad={() => setThumbnail('loaded')}
            onError={() => setThumbnail('failed')}
            className={image}
          />
        )}
        {preview !== 'failed' && original !== 'loaded' && (
          <img
            src={previewUrl(asset.id)}
            alt=""
            draggable={false}
            onLoad={() => setPreview('loaded')}
            onError={() => setPreview('failed')}
            className={image}
          />
        )}
        {original !== 'idle' && original !== 'failed' && (
          <img
            src={originalUrl(asset.id, asset.shown.resourceId)}
            alt=""
            draggable={false}
            decoding="async"
            // A large original paints blank until decoded; the preview stays under it until then.
            onLoad={(event) => {
              void event.currentTarget.decode().then(
                () => setOriginal('loaded'),
                () => setOriginal('loaded'),
              )
            }}
            onError={() => setOriginal('failed')}
            className={image}
          />
        )}
      </div>
      {preview === 'loading' && thumbnail !== 'loaded' && (
        <div className="absolute inset-0 flex items-center justify-center">
          <Spinner className="size-6 text-muted-foreground" />
        </div>
      )}
      {preview === 'failed' && thumbnail === 'failed' && (
        <p className="absolute inset-0 flex items-center justify-center text-muted-foreground">
          {m.viewer_preview_unavailable()}
        </p>
      )}
      <Resolution
        state={detailed ? (decodable ? original : 'unsupported') : original === 'loaded' ? 'loaded' : 'idle'}
      />
    </div>
  )
}

/** Says whether the pane shows the original's pixels, while it loads, or why it stays with the preview. */
function Resolution({ state }: { state: Load | 'unsupported' }) {
  if (state === 'idle') return null
  const text = {
    loading: m.duplicates_original_loading(),
    loaded: m.duplicates_original_shown(),
    failed: m.duplicates_original_failed(),
    unsupported: m.duplicates_original_unsupported(),
  }[state]
  return (
    <p
      role="status"
      className="pointer-events-none absolute bottom-2 left-2 flex items-center gap-1.5 rounded-full bg-scrim px-2.5 py-1 text-xs text-scrim-foreground backdrop-blur-sm"
    >
      {state === 'loading' && <Spinner aria-hidden className="size-3" />}
      {text}
    </p>
  )
}
