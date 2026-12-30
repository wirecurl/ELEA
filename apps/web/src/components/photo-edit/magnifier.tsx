import { cn } from 'cn'
import { LoaderCircleIcon } from 'lucide-react'
import { type Ref, useImperativeHandle, useMemo, useState } from 'react'

import { cutFor } from '@/lib/close-up'
import type { Lut } from '@/lib/color/lut'
import { type Piece, smallPicture, type Source } from '@/lib/color/painter'
import { spaceOf } from '@/lib/color/source-space'
import { boxFor, contrastPlace, MOST } from '@/lib/magnifier'
import { cropOf, type Draft, lyingOf, photoTransform, type Rect, type Size, wayBackOf } from '@/lib/photo-edit'
import { type Point, pointOf, type Projection } from '@/lib/projection'
import { m } from '@/paraglide/messages'

import { CloseUpLayer } from './close-up-layer'
import { GrainLayer } from './grain-layer'
import { useCloseUp } from './use-close-up'
import type { FullPhoto } from './use-full-photo'
import type { MagnifierTool } from './use-magnifier'
import { VignetteLayer } from './vignette-layer'

/** How many pixels of the photo tell where it has contrast. */
const LOOKED_AT = 700_000

/**
 * A part of the photo with one of its pixels for each of the screen, beside where that is in the photo below. It is for
 * the eyes only.
 */
export function Magnifier({
  ref,
  tool,
  image,
  full,
  photo,
  lut,
  draft,
  size,
  pane,
  visible,
  scale,
  corner,
}: {
  /** Puts it to a point of the pane. */
  ref: Ref<(point: Point) => void>
  tool: MagnifierTool
  /** The preview of the file. */
  image: HTMLImageElement
  full: FullPhoto
  /** The preview as it shows, whose light the pixels get. */
  photo: Source
  lut: Lut | undefined
  draft: Draft
  size: Size
  pane: Size
  /** What shows of the frame that the crop is measured in. */
  visible: Rect
  /** How large the photo is in the pane, and where in that the frame begins. */
  scale: number
  corner: { left: number; top: number }
}) {
  const ratio = window.devicePixelRatio
  const crop = cropOf(draft, size)
  const small = useMemo(() => smallPicture(image, LOOKED_AT), [image])
  const back = wayBackOf(draft, size)
  useImperativeHandle(ref, () => (point) => {
    if (tool.state !== 'shown') return
    const { x, y } = pointOf(back, {
      x: within((point.x - corner.left) / scale, visible.left, visible.width),
      y: within((point.y - corner.top) / scale, visible.top, visible.height),
    })
    tool.put({ x: x / size.width, y: y / size.height })
  })

  // Looking for it takes longer than all the rest, and most of what changes does not change it.
  const looksAt = JSON.stringify([back, size, visible])
  const start = useMemo(() => {
    const [way, whole, rect]: [Projection, Size, Rect] = JSON.parse(looksAt)
    return small && contrastPlace(small, way, whole, rect)
  }, [small, looksAt])
  const inFrame = ({ x, y }: Point) => pointOf(lyingOf(draft, size), { x: x * size.width, y: y * size.height })
  const chosen = tool.place && inFrame(tool.place)
  const wanted =
    chosen && isIn(visible, chosen)
      ? chosen
      : start
        ? inFrame(start)
        : { x: visible.left + visible.width / 2, y: visible.top + visible.height / 2 }
  // As far from the edges of the crop as leaves it filled.
  const reach = (length: number) => Math.min(MOST * ratio, length) / 2
  const [across, down] = [reach(crop.width), reach(crop.height)]
  const middle = {
    x: within(wanted.x, crop.left + across, crop.width - 2 * across),
    y: within(wanted.y, crop.top + down, crop.height - 2 * down),
  }
  const place = { x: corner.left + middle.x * scale, y: corner.top + middle.y * scale }
  const box = boxFor(place, pane, scale * ratio)
  const [width, height] = [crop.width, crop.height].map((length) => Math.min(Math.ceil(box.side * ratio), length))
  const rect = { left: Math.round(middle.x - width / 2), top: Math.round(middle.y - height / 2), width, height }

  const { piece, healed, state } = useCloseUp(
    full,
    box.side > 0 ? cutFor({ rect, scale: 1 }, draft, size) : undefined,
    draft,
    size,
    spaceOf(photo),
  )
  const [developed, setDeveloped] = useState<Piece>()
  const { vignette, grain } = draft.adjustments
  const hasGrain = lut !== undefined && Boolean(grain?.amount)
  const shown = tool.before ? healed : piece
  // On whole pixels of the screen, or it would show none as it is.
  const whole = (length: number) => Math.round(length * ratio) / ratio
  if (box.side === 0) return null
  return (
    <div
      aria-hidden
      className={cn(
        'transition-opacity duration-fade animate-in fade-in-0',
        tool.state === 'hidden' && 'pointer-events-none opacity-0',
      )}
    >
      <div
        className="pointer-events-none absolute rounded-sm ring-2 ring-scrim-foreground outline-1 outline-offset-2 outline-scrim"
        style={{
          left: corner.left + rect.left * scale,
          top: corner.top + rect.top * scale,
          width: rect.width * scale,
          height: rect.height * scale,
        }}
      />
      <div
        data-magnifier={state}
        className="absolute touch-none overflow-hidden rounded-lg bg-viewer shadow-lg ring-2 ring-scrim-foreground outline-1 outline-offset-2 outline-scrim"
        style={{ left: whole(box.left), top: whole(box.top), width: box.side, height: box.side }}
        onPointerDown={(event) => {
          event.stopPropagation()
          if (event.button === 0) tool.peek()
        }}
        onDoubleClick={(event) => event.stopPropagation()}
        onContextMenu={(event) => event.preventDefault()}
      >
        <div
          className="absolute overflow-hidden"
          style={{
            left: whole((box.side - rect.width / ratio) / 2),
            top: whole((box.side - rect.height / ratio) / 2),
            width: rect.width / ratio,
            height: rect.height / ratio,
          }}
        >
          <div className="absolute" style={{ left: -rect.left / ratio, top: -rect.top / ratio }}>
            {shown && (
              <CloseUpLayer
                image={photo}
                piece={shown}
                lut={lut}
                plain={lut === undefined}
                style={{
                  width: size.width / ratio,
                  height: size.height / ratio,
                  transform: photoTransform(draft, size, 1 / ratio),
                }}
                onDrawn={hasGrain ? setDeveloped : undefined}
              />
            )}
            {(vignette?.amount || hasGrain) && (
              <div
                className="absolute"
                style={{
                  left: crop.left / ratio,
                  top: crop.top / ratio,
                  width: crop.width / ratio,
                  height: crop.height / ratio,
                }}
              >
                {lut && vignette?.amount && (
                  <VignetteLayer
                    vignette={vignette}
                    ratio={crop.width / crop.height}
                    style={{ width: '100%', height: '100%' }}
                  />
                )}
                {hasGrain && developed && (
                  <GrainLayer photo={developed} draft={draft} size={size} sight={{ rect, scale: 1 }} />
                )}
              </div>
            )}
          </div>
        </div>
        {state !== 'loaded' && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-1.5 bg-scrim p-2 text-center text-xs text-scrim-foreground">
            {state === 'loading' && <LoaderCircleIcon className="size-4 animate-spin" />}
            {TEXTS[state]()}
          </div>
        )}
        {tool.before && state === 'loaded' && (
          <p className="absolute bottom-1.5 left-1.5 rounded-full bg-scrim px-2 py-0.5 text-xs text-scrim-foreground">
            {m.edit_magnifier_before()}
          </p>
        )}
      </div>
    </div>
  )
}

const TEXTS = {
  idle: m.zoom_full_loading,
  loading: m.zoom_full_loading,
  failed: m.edit_magnifier_failed,
  unsupported: m.edit_magnifier_unsupported,
}

const within = (value: number, start: number, length: number) => Math.min(Math.max(value, start), start + length)

const isIn = ({ left, top, width, height }: Rect, { x, y }: Point) =>
  x >= left && x <= left + width && y >= top && y <= top + height
