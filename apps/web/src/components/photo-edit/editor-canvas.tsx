import { cn } from 'cn'
import {
  type FocusEvent,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from 'react'

import { Spinner } from '@/components/ui/spinner'
import { Resolution } from '@/components/zoom/resolution'
import { ZoomControls } from '@/components/zoom/zoom-controls'
import { useSize } from '@/hooks/use-size'
import { uneditedPreviewUrl } from '@/lib/api/endpoints'
import { type Sight, sightOf } from '@/lib/close-up'
import type { Lut } from '@/lib/color/lut'
import { subjectOf } from '@/lib/color/coverage'
import { inSrgb, type Piece, sizeOf, type Source } from '@/lib/color/painter'
import { spaceOf } from '@/lib/color/source-space'
import { shapeNames } from '@/lib/mask-names'
import { maskMap } from '@/lib/mask-shape'
import { shapesOf } from '@/lib/masks'
import { cropOf, type Draft, photoTransform, type Rect, type Size, turnedSize, UNEDITED } from '@/lib/photo-edit'
import type { Point } from '@/lib/projection'
import type { PhotoFile } from '@/lib/readable'
import { actualScale, type Frame, placement } from '@/lib/zoom'

import { AimLayer } from './aim-layer'
import { BrushLayer } from './brush-layer'
import { CanvasHost } from './canvas-host'
import { CloseUpLayer } from './close-up-layer'
import { CropFrame } from './crop-frame'
import { DevelopedPhoto } from './developed-photo'
import { EyeLayer } from './eye-layer'
import { GrainLayer } from './grain-layer'
import { Magnifier } from './magnifier'
import { MaskArea, type ShowCells } from './mask-area'
import { MaskFrame, OtherShapes } from './mask-frame'
import { reachOf } from './near'
import { PersonLayer } from './person-layer'
import { SpotLayer } from './spot-layer'
import type { AimTool } from './use-aim'
import { useCloseUp, useCut } from './use-close-up'
import type { Eyes } from './use-eyes'
import { useFullPhoto } from './use-full-photo'
import type { MagnifierTool } from './use-magnifier'
import type { MaskTool } from './use-masks'
import type { PersonTool } from './use-persons'
import type { Spots } from './use-spots'
import { useSubjectMap } from './use-subject-map'
import { useStageZoom } from './use-stage-zoom'
import { VignetteLayer } from './vignette-layer'

/** Around the photo while it is cropped, so the handles at its edges can be taken. */
const MARGIN = 28
const NARROW_MARGIN = 12

/** By how much a photo may be smaller than its pixels before that shows. */
const NEARLY = 1.05

const isIn = ({ left, top, width, height }: Rect, { x, y }: Point) =>
  x >= left && y >= top && x < left + width && y < top + height

/** The chosen mask, whose shapes can be moved and painted. */
export interface MasksOnPhoto {
  tool: MaskTool
  /** Whether the photo may show where the mask is. */
  showsArea: boolean
}

/** Keys for the photo from anywhere in the editor. They say whether they took one. */
export interface CanvasKeys {
  onKey: (event: KeyboardEvent) => boolean
  /** Before the element that has the focus. */
  onHoldKey: (event: KeyboardEvent) => boolean
  onFocus: (event: FocusEvent) => void
}

/**
 * The photo as the draft has it: while `cropping` all of it, with the crop to draw over it, otherwise what the crop
 * leaves, which can be enlarged. Comparing shows the file then, or the same part of it without its light and colour.
 */
export function EditorCanvas({
  ref,
  assetId,
  file,
  draft,
  size,
  cropping,
  comparing,
  photo,
  healed,
  ground,
  lut,
  masks,
  persons,
  spots,
  eyes,
  image,
  onPick,
  aim,
  magnifier,
  caption,
  onLoad,
  onError,
  onChange,
  onSettle,
}: {
  ref: Ref<CanvasKeys>
  assetId: string
  /** The photo at its full size. */
  file: PhotoFile | undefined
  draft: Draft | undefined
  size: Size | undefined
  cropping: boolean
  comparing: boolean
  /** Its preview with the spots, the eyes and the detail of the draft, once these are drawn. */
  photo: Source | undefined
  /** The same with nothing but its spots and eyes. */
  healed: Source | undefined
  /** What both are drawn from, which the preview of the file shows already. */
  ground: Source | undefined
  /** Light and colour, unless they are neutral. */
  lut: Lut | undefined
  masks: MasksOnPhoto | undefined
  /** Those of whom one is to be chosen, while that is so. */
  persons: PersonTool | undefined
  /** The spots, while these are being set. */
  spots: Spots | undefined
  /** The red eyes, while these are. */
  eyes: Eyes | undefined
  /** The preview of its file. */
  image: HTMLImageElement | undefined
  /** Gets the place in the photo that is tapped, in parts of its longer side, while something is to be picked there. */
  onPick: ((place: readonly number[]) => void) | undefined
  /** What a drag over the photo changes the colours by, while it does. */
  aim: AimTool | undefined
  /** What shows a part of the photo in its own pixels, where that can be. */
  magnifier: MagnifierTool | undefined
  /** Below the photo. */
  caption: ReactNode
  onLoad: (image: HTMLImageElement) => void
  onError: () => void
  onChange: (draft: Draft) => void
  onSettle: () => void
}) {
  const pane = useRef<HTMLDivElement>(null)
  const tool = masks?.tool
  const showsArea = masks !== undefined && masks.showsArea && (masks.tool.showsArea || masks.tool.isMoving)
  const map = tool?.drawn && subjectOf(tool.drawn)
  const subject = useSubjectMap(photo, assetId, map)
  const box = useSize(pane) ?? { width: 0, height: 0 }
  const shown = comparing && cropping ? UNEDITED : draft
  const frame = shown && size && turnedSize(size, shown.quarterTurns)
  const view = draft && size && !cropping ? cropOf(draft, size) : frame && { left: 0, top: 0, ...frame }
  const margin = cropping ? MARGIN : NARROW_MARGIN
  const room: Frame | undefined = view && {
    width: Math.max(0, box.width - 2 * margin),
    height: Math.max(0, box.height - 2 * margin),
    aspect: view.width / view.height,
  }
  const actual = room && view ? actualScale(room, view.width, window.devicePixelRatio) : 1
  const pickPlace = useRef<(point: Point) => void>(null)
  const zoom = useStageZoom(pane, cropping ? undefined : room, margin, actual)
  useImperativeHandle(ref, () => ({ onKey: zoom.onKey, onHoldKey: zoom.onHoldKey, onFocus: zoom.onFocus }))
  const shows = room && placement(zoom.view, room)
  const scale = shows && view ? shows.width / view.width : 0
  // On whole pixels of the screen, or the photo would lose its sharpness where each of its pixels is one of them.
  const whole = (length: number) => Math.round(length * window.devicePixelRatio) / window.devicePixelRatio
  const corner = shows && { left: whole(margin + shows.left), top: whole(margin + shows.top) }
  const tap = (point: Point, pointerType: string) => {
    if (!onPick && !eyes) pickPlace.current?.(point)
    else if (draft && size && view && corner && scale > 0) {
      const at = { x: view.left + (point.x - corner.left) / scale, y: view.top + (point.y - corner.top) / scale }
      if (!isIn(view, at)) return
      const map = maskMap(draft, size)
      if (onPick) onPick(map.toPhoto(at))
      else eyes?.add({ at: map.toPhoto(at), reach: reachOf(pointerType, map.scaleAt(at) * scale) })
    }
  }
  const place = shown &&
    size && {
      width: size.width * scale,
      height: size.height * scale,
      transform: photoTransform(shown, size, scale),
    }
  /** What shows as it is, unless that is the file itself. */
  const plain = comparing ? (cropping ? undefined : healed) : lut ? undefined : photo
  const bare = useMemo(
    () => (plain instanceof HTMLCanvasElement && plain !== ground ? inSrgb(plain) : undefined),
    [plain, ground],
  )
  const vignette = lut && !comparing ? draft?.adjustments.vignette : undefined
  const cut = draft && size && cropOf(draft, size)
  // It belongs to what the crop leaves, so there is none while that changes.
  const hasGrain = lut !== undefined && !comparing && !cropping && Boolean(draft?.adjustments.grain?.amount)
  const [developed, setDeveloped] = useState<Piece>()
  const showCells = useRef<ShowCells>(null)
  const [closer, setCloser] = useState<Piece>()
  const enlarged = room && view && !cropping && zoom.view.scale > 1 && scale > 0
  const seen = enlarged ? sightOf(zoom.view, room, view, scale * window.devicePixelRatio) : undefined
  const { sight: held, cut: part } = useCut(seen, view, draft, size, photo && sizeOf(photo))
  // Each pixel of the photo has one of the screen from here on.
  const isReduced = scale > 0 && scale * window.devicePixelRatio * NEARLY < 1
  const magnifies = magnifier?.state !== undefined && isReduced && !cropping
  // Also of a photo no larger than its preview, which has lost some of its noise.
  const full = useFullPhoto(file, part !== undefined || magnifies, size)
  const closeUp = useCloseUp(full, part, draft, size, photo ? spaceOf(photo) : 'srgb')
  const piece = comparing ? closeUp.healed : closeUp.piece
  // At rest all of it shows; the size it has on the way to a close-up does not matter.
  const sight: Sight | undefined =
    held ?? (view && { rect: view, scale: (scale / zoom.view.scale) * window.devicePixelRatio })
  return (
    <>
      <div
        ref={pane}
        {...zoom.stage}
        onPointerUp={(event) => {
          const point = zoom.tapped(event)
          zoom.stage.onPointerUp(event)
          if (point) tap(point, event.pointerType)
        }}
        // Its first click has looked for an eye.
        onDoubleClick={eyes ? undefined : zoom.stage.onDoubleClick}
        className={cn(
          'relative min-h-0 flex-1 overflow-hidden bg-viewer select-none',
          !cropping && 'touch-none',
          ((onPick && !persons) || eyes) && 'cursor-crosshair',
          aim && 'cursor-ns-resize',
        )}
      >
        <div
          className={cn('absolute', !cropping && 'overflow-hidden')}
          style={view && { ...corner, width: view.width * scale, height: view.height * scale }}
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
            {bare && place && <CanvasHost canvas={bare} hidden={false} style={place} />}
            {photo && place && (lut || !cropping) && (
              <DevelopedPhoto
                image={photo}
                lut={lut}
                shown={lut !== undefined && !comparing}
                style={place}
                onDrawn={hasGrain ? setDeveloped : undefined}
              />
            )}
            {photo && place && piece && (
              <CloseUpLayer
                image={photo}
                piece={piece}
                lut={lut}
                plain={lut === undefined || comparing}
                style={place}
                onDrawn={hasGrain ? setCloser : undefined}
              />
            )}
            {photo && vignette?.amount && cut && (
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
          {hasGrain && developed && draft && size && sight && scale > 0 && (
            <GrainLayer photo={(piece && closer) ?? developed} draft={draft} size={size} sight={sight} />
          )}
          {photo && place && view && tool?.mask && (showsArea || tool.paints) && (subject ?? !map) && !comparing && (
            <div className="absolute" style={{ left: -view.left * scale, top: -view.top * scale }}>
              <MaskArea
                ref={showCells}
                image={photo}
                mask={tool.mask}
                subject={subject}
                hidden={!showsArea}
                style={place}
              />
            </div>
          )}
          {cropping && draft && size && scale > 0 && !comparing && (
            <CropFrame draft={draft} size={size} scale={scale} onChange={onChange} onSettle={onSettle} />
          )}
        </div>
        {/* Its handles may lie beyond what the crop leaves. */}
        {tool?.shape && !onPick && draft && size && view && corner && scale > 0 && !comparing && (
          <div
            className="absolute"
            style={{ left: corner.left - view.left * scale, top: corner.top - view.top * scale }}
          >
            <OtherShapes
              shapes={tool.mask ? shapesOf([tool.mask]).toSpliced(tool.index, 1) : []}
              draft={draft}
              size={size}
              scale={scale}
            />
            {!tool.paints && (
              <MaskFrame
                shape={tool.shape}
                name={tool.drawn && shapeNames(tool.drawn)[tool.index]}
                isFurther={tool.index > 0}
                draft={draft}
                size={size}
                scale={scale}
                onChange={(shape) => tool.setShape(shape, 'shape')}
                onMoving={tool.setMoving}
                onSettle={onSettle}
              />
            )}
          </div>
        )}
        {tool?.drawn &&
          tool.paints &&
          (subject ?? !map) &&
          !onPick &&
          photo &&
          draft &&
          size &&
          view &&
          corner &&
          scale > 0 &&
          !comparing && (
            <BrushLayer
              tool={tool}
              image={photo}
              subject={subject}
              draft={draft}
              size={size}
              scale={scale}
              corner={{ left: corner.left - view.left * scale, top: corner.top - view.top * scale }}
              onCells={(cells, changed) => showCells.current?.(cells, changed)}
            />
          )}
        {spots && draft && size && view && corner && scale > 0 && !comparing && (
          <SpotLayer
            tool={spots}
            draft={draft}
            size={size}
            scale={scale}
            corner={{ left: corner.left - view.left * scale, top: corner.top - view.top * scale }}
          />
        )}
        {eyes && draft && size && view && corner && scale > 0 && !comparing && (
          <EyeLayer
            tool={eyes}
            draft={draft}
            size={size}
            scale={scale}
            corner={{ left: corner.left - view.left * scale, top: corner.top - view.top * scale }}
          />
        )}
        {persons && place && draft && size && view && corner && scale > 0 && !comparing && (
          <PersonLayer
            tool={persons}
            draft={draft}
            size={size}
            scale={scale}
            corner={{ left: corner.left - view.left * scale, top: corner.top - view.top * scale }}
            style={place}
          />
        )}
        {aim && draft && size && view && corner && scale > 0 && !comparing && (
          <AimLayer tool={aim} draft={draft} size={size} view={view} scale={scale} corner={corner} />
        )}
        {magnifies && magnifier && image && photo && draft && size && room && view && corner && (
          <Magnifier
            ref={pickPlace}
            tool={magnifier}
            image={image}
            full={full}
            photo={photo}
            lut={lut}
            draft={draft}
            size={size}
            pane={box}
            visible={sightOf(zoom.view, room, view, 1).rect}
            scale={scale}
            corner={{ left: corner.left - view.left * scale, top: corner.top - view.top * scale }}
          />
        )}
        {!frame && (
          <div className="absolute inset-0 flex items-center justify-center">
            <Spinner className="size-6 text-muted-foreground" />
          </div>
        )}
        {zoom.holds && <div className="absolute inset-0 cursor-grab active:cursor-grabbing" />}
        {closeUp.state !== 'loaded' && <Resolution state={closeUp.state} />}
      </div>
      <div className="grid shrink-0 grid-cols-[1fr_auto_1fr] items-center sm:min-h-10">
        <div className="col-start-2">{caption}</div>
        {room && !cropping && (
          <div className="flex justify-end pr-2">
            <ZoomControls scale={zoom.view.scale} actual={actual} onZoom={zoom.by} onReset={zoom.reset} />
          </div>
        )}
      </div>
    </>
  )
}
