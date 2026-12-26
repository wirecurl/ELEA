import { cn } from 'cn'
import { useRef, useState } from 'react'

import { Spinner } from '@/components/ui/spinner'
import { useSize } from '@/hooks/use-size'
import { uneditedPreviewUrl } from '@/lib/api/endpoints'
import type { Mask } from '@/lib/api/schema.gen'
import type { Lut } from '@/lib/color/lut'
import { cropOf, type Draft, photoTransform, type Size, turnedSize, UNEDITED } from '@/lib/photo-edit'

import { CropFrame } from './crop-frame'
import { DevelopedPhoto } from './developed-photo'
import { type Developed, GrainLayer } from './grain-layer'
import { MaskArea } from './mask-area'
import { MaskFrame } from './mask-frame'
import { VignetteLayer } from './vignette-layer'

/** Around the photo while it is cropped, so the handles at its edges can be taken. */
const MARGIN = 28
const NARROW_MARGIN = 12

export interface MaskOnPhoto {
  mask: Mask
  showsArea: boolean
  onChange: (mask: Mask) => void
  onMoving: (moving: boolean) => void
}

/**
 * The photo as the draft has it: while `cropping` all of it, with the crop to draw over it, otherwise what the crop
 * leaves. Comparing shows the file then, or the same part of it without its light and colour.
 */
export function EditorCanvas({
  assetId,
  draft,
  size,
  cropping,
  comparing,
  image,
  lut,
  mask,
  onLoad,
  onError,
  onChange,
  onSettle,
}: {
  assetId: string
  draft: Draft | undefined
  size: Size | undefined
  cropping: boolean
  comparing: boolean
  image: HTMLImageElement | undefined
  /** Light and colour, unless they are neutral. */
  lut: Lut | undefined
  /** The mask whose shape can be moved. */
  mask: MaskOnPhoto | undefined
  onLoad: (image: HTMLImageElement) => void
  onError: () => void
  onChange: (draft: Draft) => void
  onSettle: () => void
}) {
  const pane = useRef<HTMLDivElement>(null)
  const box = useSize(pane) ?? { width: 0, height: 0 }
  const shown = comparing && cropping ? UNEDITED : draft
  const frame = shown && size && turnedSize(size, shown.quarterTurns)
  const view = draft && size && !cropping ? cropOf(draft, size) : frame && { left: 0, top: 0, ...frame }
  const margin = cropping ? MARGIN : NARROW_MARGIN
  const scale = view
    ? Math.max(0, Math.min((box.width - 2 * margin) / view.width, (box.height - 2 * margin) / view.height))
    : 0
  const place = shown &&
    size && {
      width: size.width * scale,
      height: size.height * scale,
      transform: photoTransform(shown, size, scale),
    }
  const vignette = lut && !comparing ? draft?.adjustments.vignette : undefined
  const cut = draft && size && cropOf(draft, size)
  // It belongs to what the crop leaves, so there is none while that changes.
  const hasGrain = lut !== undefined && !comparing && !cropping && Boolean(draft?.adjustments.grain?.amount)
  const [developed, setDeveloped] = useState<Developed>()
  return (
    <div ref={pane} className="relative min-h-0 flex-1 overflow-hidden bg-viewer select-none">
      <div
        className={cn('absolute top-1/2 left-1/2 -translate-1/2', !cropping && 'overflow-hidden')}
        style={view && { width: view.width * scale, height: view.height * scale }}
      >
        <div className="absolute" style={view && { left: -view.left * scale, top: -view.top * scale }}>
          <img
            src={uneditedPreviewUrl(assetId)}
            alt=""
            draggable={false}
            onLoad={({ currentTarget }) => onLoad(currentTarget)}
            onError={onError}
            className={cn('absolute top-0 left-0 max-w-none origin-top-left', !frame && 'invisible')}
            style={place}
          />
          {image && place && (lut || !cropping) && (
            <DevelopedPhoto
              image={image}
              lut={lut}
              shown={lut !== undefined && !comparing}
              style={place}
              onDrawn={hasGrain ? setDeveloped : undefined}
            />
          )}
          {image && vignette?.amount && cut && (
            <VignetteLayer
              vignette={vignette}
              ratio={cut.width / cut.height}
              // A pixel wider all around: put on whole pixels, it would leave a bright line at an edge.
              style={{
                left: cut.left * scale - 1,
                top: cut.top * scale - 1,
                width: cut.width * scale + 2,
                height: cut.height * scale + 2,
              }}
            />
          )}
        </div>
        {hasGrain && developed && draft && size && view && scale > 0 && (
          <GrainLayer photo={developed} draft={draft} size={size} shown={Math.max(view.width, view.height) * scale} />
        )}
        {image && place && view && mask?.showsArea && !comparing && (
          <div className="absolute" style={{ left: -view.left * scale, top: -view.top * scale }}>
            <MaskArea image={image} mask={mask.mask} style={place} />
          </div>
        )}
        {cropping && draft && size && scale > 0 && !comparing && (
          <CropFrame draft={draft} size={size} scale={scale} onChange={onChange} onSettle={onSettle} />
        )}
      </div>
      {/* Its handles may lie beyond what the crop leaves. */}
      {mask && draft && size && view && scale > 0 && !comparing && (
        <div
          className="absolute top-1/2 left-1/2"
          style={{
            translate: `${(-view.width / 2 - view.left) * scale}px ${(-view.height / 2 - view.top) * scale}px`,
          }}
        >
          <MaskFrame
            mask={mask.mask}
            draft={draft}
            size={size}
            scale={scale}
            onChange={mask.onChange}
            onMoving={mask.onMoving}
            onSettle={onSettle}
          />
        </div>
      )}
      {!frame && (
        <div className="absolute inset-0 flex items-center justify-center">
          <Spinner className="size-6 text-muted-foreground" />
        </div>
      )}
    </div>
  )
}
