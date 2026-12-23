import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { NumberField as NumberFieldPrimitive } from '@base-ui/react/number-field'
import { useQuery } from '@tanstack/react-query'
import { cn } from 'cn'
import {
  CaretsToAxisDashedVerticalIcon,
  RectangleHorizontalIcon,
  RectangleVerticalIcon,
  RotateCcwSquareIcon,
  RotateCwSquareIcon,
  SquareSplitHorizontalIcon,
  Undo2Icon,
} from 'lucide-react'
import { type KeyboardEvent, type RefObject, useId, useRef, useState } from 'react'

import { LoadError } from '@/components/load-error'
import { ActionButton } from '@/components/selection/action-button'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Slider } from '@/components/ui/slider'
import { Spinner } from '@/components/ui/spinner'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { shownResource } from '@/components/viewer/resource'
import { useSize } from '@/hooks/use-size'
import { assetQuery, uneditedPreviewUrl } from '@/lib/api/endpoints'
import {
  type Draft,
  draftOf,
  hasOrientation,
  MAX_STRAIGHTEN,
  mirror,
  photoMatrix,
  photoSize,
  pixelsOf,
  type Ratio,
  sameEdit,
  settingsOf,
  type Size,
  STRAIGHTEN_STEP,
  straightenTo,
  turn,
  turnedSize,
  UNEDITED,
  withRatio,
  withUpright,
} from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

import { CropFrame } from './crop-frame'
import { useHold } from './use-hold'
import { usePhotoEdits } from './use-photo-edits'

/** Around the photo, so the handles at its edges can be taken. */
const MARGIN = 28

const RATIOS: { value: Ratio; label: () => string }[] = [
  { value: 'free', label: m.edit_ratio_free },
  { value: 'original', label: m.edit_ratio_original },
  { value: 'square', label: m.edit_ratio_square },
  { value: '4:3', label: () => '4:3' },
  { value: '3:2', label: () => '3:2' },
  { value: '16:9', label: () => '16:9' },
]

/** Turns, mirrors, straightens and crops a photo on the whole screen. The file stays as it is. */
export function PhotoEditor({
  assetId,
  open,
  onOpenChange,
}: {
  assetId: string
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const editor = useRef<HTMLDivElement>(null)
  return (
    <DialogPrimitive.Root open={open} onOpenChange={onOpenChange}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          // On the editor itself its shortcuts work at once; a focused button would show its tooltip first.
          initialFocus={editor}
          className="fixed inset-0 z-50 flex flex-col overflow-hidden bg-background text-foreground outline-none data-open:animate-in data-open:fade-in-0"
        >
          <Editor ref={editor} assetId={assetId} onClose={() => onOpenChange(false)} />
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}

function Editor({
  assetId,
  onClose,
  ref,
}: {
  assetId: string
  onClose: () => void
  ref: RefObject<HTMLDivElement | null>
}) {
  const asset = useQuery(assetQuery(assetId))
  const [preview, setPreview] = useState<Size | 'failed'>()
  const [changed, setChanged] = useState<Draft>()
  const [comparing, setComparing] = useState(false)
  const edits = usePhotoEdits()

  const ready = asset.data && preview && preview !== 'failed' ? { asset: asset.data, preview } : undefined
  const size = ready && photoSize(shownResource(ready.asset), ready.preview)
  const saved = asset.data?.edit?.settings ?? UNEDITED
  const draft = changed ?? (size && draftOf(saved, size))
  const settings = draft && size && settingsOf(draft, size)
  const cut = settings && size && pixelsOf(settings.crop, turnedSize(size, settings.quarterTurns))
  const change = (make: (draft: Draft, size: Size) => Draft) => {
    if (draft && size && !edits.pending) setChanged(make(draft, size))
  }

  const save = async () => {
    if (!settings || edits.pending) return
    // Saved again, an edit that could not be drawn is tried once more.
    const same = sameEdit(settings, saved) && asset.data?.edit?.state !== 'failed'
    if (same || (await edits.set(assetId, settings))) onClose()
  }
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    if (event.target instanceof HTMLInputElement && event.target.type !== 'range') return
    if (event.key === 'r') change((current) => turn(current, 1))
    else if (event.key === 'R') change((current) => turn(current, 3))
    else if (event.key === 'm') change(mirror)
    else return
    event.preventDefault()
  }

  return (
    <div ref={ref} tabIndex={-1} className="flex min-h-0 flex-1 flex-col outline-none" onKeyDown={onKeyDown}>
      <header className="flex shrink-0 items-center gap-1 border-b px-2 py-2 pt-[max(--spacing(2),env(safe-area-inset-top))] sm:gap-2 sm:px-3">
        <Button variant="ghost" onClick={onClose}>
          {m.ui_cancel()}
        </Button>
        <DialogPrimitive.Title className="min-w-0 flex-1 truncate text-center font-medium max-sm:sr-only">
          {m.edit_title()}
        </DialogPrimitive.Title>
        <span className="flex-1 sm:hidden" />
        <Compare comparing={comparing} onCompare={setComparing} disabled={!ready} />
        <ActionButton
          label={m.edit_reset()}
          icon={Undo2Icon}
          onClick={() => change((_, whole) => draftOf(UNEDITED, whole))}
        />
        <Button onClick={() => void save()} disabled={!settings || edits.pending}>
          {edits.pending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </header>
      {asset.isError || preview === 'failed' ? (
        <div className="flex flex-1 items-center justify-center p-4">
          {asset.isError ? (
            <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
          ) : (
            <p className="max-w-md text-center text-muted-foreground">{m.viewer_preview_unavailable()}</p>
          )}
        </div>
      ) : (
        <Canvas
          assetId={assetId}
          draft={draft}
          size={size}
          comparing={comparing}
          onPreview={setPreview}
          onChange={(next) => change(() => next)}
        />
      )}
      <p role="status" className="h-5 shrink-0 text-center text-xs text-muted-foreground tabular-nums">
        {cut && m.info_pixels({ width: cut.width, height: cut.height })}
      </p>
      <Controls draft={draft} size={size} onChange={change} />
    </div>
  )
}

/** Shows the photo without its edit for as long as it is held. */
function Compare({
  comparing,
  onCompare,
  disabled,
}: {
  comparing: boolean
  onCompare: (comparing: boolean) => void
  disabled: boolean
}) {
  const hold = useHold(comparing, onCompare)
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label={m.edit_compare()}
            disabled={disabled}
            className="touch-none"
            {...hold}
          />
        }
      >
        <SquareSplitHorizontalIcon />
      </TooltipTrigger>
      <TooltipContent>{m.edit_compare()}</TooltipContent>
    </Tooltip>
  )
}

/** The photo as the draft has it, with its crop to draw over it. */
function Canvas({
  assetId,
  draft,
  size,
  comparing,
  onPreview,
  onChange,
}: {
  assetId: string
  draft: Draft | undefined
  size: Size | undefined
  comparing: boolean
  onPreview: (preview: Size | 'failed') => void
  onChange: (draft: Draft) => void
}) {
  const pane = useRef<HTMLDivElement>(null)
  const box = useSize(pane) ?? { width: 0, height: 0 }
  const shown = comparing ? UNEDITED : draft
  const frame = shown && size && turnedSize(size, shown.quarterTurns)
  const scale = frame
    ? Math.max(0, Math.min((box.width - 2 * MARGIN) / frame.width, (box.height - 2 * MARGIN) / frame.height))
    : 0
  return (
    <div ref={pane} className="relative min-h-0 flex-1 overflow-hidden bg-viewer select-none">
      <div
        className="absolute top-1/2 left-1/2 -translate-1/2"
        style={frame && { width: frame.width * scale, height: frame.height * scale }}
      >
        <img
          src={uneditedPreviewUrl(assetId)}
          alt=""
          draggable={false}
          onLoad={({ currentTarget: { naturalWidth: width, naturalHeight: height } }) => onPreview({ width, height })}
          onError={() => onPreview('failed')}
          className={cn('absolute top-0 left-0 max-w-none origin-top-left', !frame && 'invisible')}
          style={
            shown &&
            size && {
              width: size.width * scale,
              height: size.height * scale,
              transform: `matrix(${photoMatrix(shown, size, scale).join()})`,
            }
          }
        />
        {draft && size && scale > 0 && !comparing && (
          <CropFrame draft={draft} size={size} scale={scale} onChange={onChange} />
        )}
      </div>
      {!frame && (
        <div className="absolute inset-0 flex items-center justify-center">
          <Spinner className="size-6 text-muted-foreground" />
        </div>
      )}
    </div>
  )
}

function Controls({
  draft,
  size,
  onChange,
}: {
  draft: Draft | undefined
  size: Size | undefined
  onChange: (make: (draft: Draft, size: Size) => Draft) => void
}) {
  const straighten = useId()
  const degrees = draft?.straighten ?? 0
  const setDegrees = (value: number) => onChange((current, whole) => straightenTo(current, whole, value))
  const ratios = RATIOS.map(({ value, label }) => ({
    value,
    label: label(),
    // The photo may be too small to be cut to it.
    disabled: !draft || !size || (value !== draft.ratio && withRatio(draft, size, value) === draft),
  }))
  const upright = draft?.upright ? 'upright' : 'across'

  return (
    <div className="flex shrink-0 flex-wrap items-center justify-center gap-x-6 gap-y-2 border-t px-3 pt-2 pb-[max(--spacing(2),env(safe-area-inset-bottom))]">
      <div className="flex items-center gap-1" role="group" aria-label={m.edit_turn()}>
        <ActionButton
          label={m.action_turn_left()}
          shortcut="Shift+R"
          icon={RotateCcwSquareIcon}
          onClick={() => onChange((current) => turn(current, 3))}
        />
        <ActionButton
          label={m.action_turn_right()}
          shortcut="R"
          icon={RotateCwSquareIcon}
          onClick={() => onChange((current) => turn(current, 1))}
        />
        <ActionButton
          label={m.edit_mirror()}
          shortcut="M"
          icon={CaretsToAxisDashedVerticalIcon}
          onClick={() => onChange(mirror)}
        />
      </div>
      <div className="flex max-w-md min-w-72 flex-1 items-center gap-3">
        <span id={straighten} className="text-sm">
          {m.edit_straighten()}
        </span>
        <Slider
          aria-labelledby={straighten}
          value={[degrees]}
          min={-MAX_STRAIGHTEN}
          max={MAX_STRAIGHTEN}
          step={STRAIGHTEN_STEP}
          largeStep={1}
          disabled={!draft}
          onValueChange={(value) => setDegrees([value].flat()[0] ?? 0)}
          // Filled from its left end, zero would look like half of something.
          className="flex-1 **:data-[slot=slider-range]:bg-transparent"
        />
        <NumberFieldPrimitive.Root
          value={degrees}
          min={-MAX_STRAIGHTEN}
          max={MAX_STRAIGHTEN}
          step={STRAIGHTEN_STEP}
          largeStep={1}
          locale={getLocale()}
          format={{ style: 'unit', unit: 'degree', unitDisplay: 'narrow', maximumFractionDigits: 1 }}
          disabled={!draft}
          onValueChange={(value) => value !== null && setDegrees(value)}
        >
          <NumberFieldPrimitive.Input
            render={<Input className="w-19 text-right tabular-nums" />}
            aria-labelledby={straighten}
          />
        </NumberFieldPrimitive.Root>
      </div>
      <div className="flex max-w-full flex-wrap items-center justify-center gap-2">
        <ToggleGroup
          aria-label={m.edit_ratio()}
          value={draft ? [draft.ratio] : []}
          onValueChange={([picked]) => {
            const ratio = RATIOS.find(({ value }) => value === picked)?.value
            if (ratio) onChange((current, whole) => withRatio(current, whole, ratio))
          }}
          spacing={0}
          className="max-w-full overflow-x-auto p-0.5"
        >
          {ratios.map(({ value, label, disabled }) => (
            <ToggleGroupItem key={value} value={value} disabled={disabled} className="max-sm:px-2.5">
              {label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <ToggleGroup
          aria-label={m.edit_orientation()}
          value={draft && hasOrientation(draft) ? [upright] : []}
          onValueChange={([picked]) => {
            if (picked !== undefined) onChange((current, whole) => withUpright(current, whole, picked === 'upright'))
          }}
          disabled={!draft || !hasOrientation(draft)}
          spacing={0}
          className="shrink-0"
        >
          <ToggleGroupItem value="across" aria-label={m.edit_across()}>
            <RectangleHorizontalIcon />
          </ToggleGroupItem>
          <ToggleGroupItem value="upright" aria-label={m.edit_upright()}>
            <RectangleVerticalIcon />
          </ToggleGroupItem>
        </ToggleGroup>
      </div>
    </div>
  )
}
