import {
  BrushIcon,
  CircleDashedIcon,
  ContrastIcon,
  CopyIcon,
  EraserIcon,
  EyeIcon,
  PipetteIcon,
  PlusIcon,
  SquareSplitVerticalIcon,
  Trash2Icon,
} from 'lucide-react'

import { EntryMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { Mask } from '@/lib/api/schema.gen'
import { MASK_NAMES, maskAmountName, maskName, rangeWords } from '@/lib/mask-names'
import { newMask } from '@/lib/mask-shape'
import { hasShape, invertedMask, MASK_AMOUNTS, MAX_MASKS } from '@/lib/masks'
import type { Draft, Size } from '@/lib/photo-edit'
import { type Brush, BRUSH_SIZES, NEW_BRUSH, roomIn } from '@/lib/stroke'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import { BrightnessSlider } from './brightness-slider'
import { EDITOR_KEYS } from './editor-shortcuts'
import { MaskPicture } from './mask-picture'
import { EXPOSURE_RANGE, TRACKS } from './slider-ranges'
import { TintControls } from './tint-controls'
import type { Picker } from './use-picker'

const KINDS = [
  { kind: 'gradient', icon: SquareSplitVerticalIcon },
  { kind: 'circle', icon: CircleDashedIcon },
] as const

/** The masks of a photo, and what the chosen one of them changes. */
export function MaskControls({
  draft,
  size,
  chosen,
  showsArea,
  painting,
  brush,
  tint,
  onPainting,
  onBrush,
  onBeginBrush,
  onChoose,
  onShowArea,
  onMasks,
  onRemove,
  onMoving,
  onSettle,
}: {
  draft: Draft | undefined
  size: Size | undefined
  /** Which mask is chosen, -1 when there is none, and the one after the last while a brush is to begin that. */
  chosen: number
  /** Whether the photo shows where the mask is. */
  showsArea: boolean
  /** Whether the brush has the pointer over the photo. */
  painting: boolean
  brush: Brush
  /** Picks the colour a mask is left in, where the server knows that. */
  tint: Pick<Picker, 'isOn' | 'toggle'> | undefined
  onPainting: (paints: boolean) => void
  onBrush: (brush: Brush) => void
  onBeginBrush: () => void
  onChoose: (index: number) => void
  onShowArea: (shows: boolean) => void
  /** `subject` is what was changed: changes of the same thing in a row are one step. */
  onMasks: (masks: readonly Mask[], subject?: string) => void
  onRemove: () => void
  /** Whether the area is being changed, which has to be seen meanwhile. */
  onMoving: (moving: boolean) => void
  onSettle: () => void
}) {
  const masks = draft?.masks ?? []
  const mask = masks[chosen] as Mask | undefined
  const begins = chosen === masks.length
  const shown = begins ? [...masks, {}] : masks
  const change = (next: Partial<Mask>, part?: string) =>
    onMasks(masks.with(chosen, { ...mask, ...next }), part && `masks.${chosen}.${part}`)
  const add = (added: Mask) => {
    onMasks([...masks, added])
    onChoose(masks.length)
    onShowArea(true)
  }
  const blocked = masks.length >= MAX_MASKS ? m.edit_masks_most({ count: MAX_MASKS }) : undefined

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between">
        <h3 className="text-sm font-medium">{m.edit_masks()}</h3>
        <EntryMenu
          label={m.edit_mask_add()}
          icon={PlusIcon}
          groups={[
            [
              ...KINDS.map(({ kind, icon }) => ({
                key: kind,
                label: MASK_NAMES[kind](),
                icon,
                blocked,
                run: () => draft && size && add(newMask(kind, draft, size)),
              })),
              { key: 'brush', label: MASK_NAMES.brush(), icon: BrushIcon, blocked, run: onBeginBrush },
            ],
          ]}
        />
      </div>
      {shown.length === 0 && (
        <Empty className="p-6">
          <EmptyHeader>
            <EmptyTitle>{m.edit_masks_empty()}</EmptyTitle>
            <EmptyDescription>{m.edit_masks_about()}</EmptyDescription>
          </EmptyHeader>
        </Empty>
      )}
      {draft && size && shown.length > 0 && (
        <ul aria-label={m.edit_masks()} className="flex flex-col">
          {shown.map((each, index) => (
            <li key={index}>
              <Button
                variant="ghost"
                aria-current={index === chosen || undefined}
                onClick={() => onChoose(index)}
                className="h-auto w-full justify-start gap-3 rounded-xl p-2 text-left aria-[current]:bg-muted"
              >
                <MaskPicture mask={each} draft={draft} size={size} />
                <span className="flex min-w-0 flex-col">
                  <span className="truncate text-sm font-medium">{maskName(shown, index)}</span>
                  {each.brightness && (
                    <span className="truncate text-xs font-normal text-muted-foreground">
                      {rangeWords(each.brightness)}
                    </span>
                  )}
                </span>
              </Button>
            </li>
          ))}
        </ul>
      )}
      {begins && (
        <section aria-label={maskName(shown, chosen)} className="flex flex-col gap-2 pt-1">
          <p className="text-sm text-muted-foreground">{m.edit_brush_about()}</p>
          <BrushControls brush={brush} onBrush={onBrush} />
        </section>
      )}
      {mask && (
        <section aria-label={maskName(masks, chosen)} className="flex flex-col gap-2">
          <div className="flex items-center gap-1 pt-1">
            <h3 className="min-w-0 flex-1 truncate text-sm font-medium">{maskName(masks, chosen)}</h3>
            <IconButton
              label={m.edit_mask_area()}
              aria-pressed={showsArea}
              className="aria-pressed:bg-muted"
              onClick={() => onShowArea(!showsArea)}
            >
              <EyeIcon />
            </IconButton>
            {hasShape(mask) && (
              <IconButton
                label={m.edit_brush()}
                shortcut={EDITOR_KEYS.brush}
                aria-pressed={painting}
                className="aria-pressed:bg-muted"
                onClick={() => onPainting(!painting)}
              >
                <BrushIcon />
              </IconButton>
            )}
            <IconButton
              label={m.edit_mask_invert()}
              aria-pressed={mask.inverted ?? false}
              className="aria-pressed:bg-muted"
              onClick={() => change(invertedMask(mask))}
            >
              <ContrastIcon />
            </IconButton>
            <EntryMenu
              label={m.menu_more()}
              groups={[
                [
                  {
                    key: 'duplicate',
                    label: m.edit_mask_duplicate(),
                    icon: CopyIcon,
                    blocked,
                    run: () => add(mask),
                  },
                ],
                [
                  {
                    key: 'delete',
                    label: m.edit_mask_delete(),
                    icon: Trash2Icon,
                    destructive: true,
                    shortcut: EDITOR_KEYS.removeMask,
                    run: onRemove,
                  },
                ],
              ]}
            />
          </div>
          {painting && <BrushControls brush={brush} onBrush={onBrush} erasable full={roomIn(masks, mask) < 1} />}
          <BrightnessSlider
            range={mask.brightness}
            labelEnd={
              tint && (
                <IconButton
                  size="icon-sm"
                  label={m.edit_mask_tint_pick()}
                  aria-pressed={tint.isOn}
                  className="text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground"
                  onClick={tint.toggle}
                  onDoubleClick={(event) => event.stopPropagation()}
                >
                  <PipetteIcon />
                </IconButton>
              )
            }
            onChange={(brightness) => {
              onMoving(true)
              change({ brightness }, 'brightness')
            }}
            onSettle={() => {
              onMoving(false)
              onSettle()
            }}
          />
          {mask.color && (
            <TintControls
              range={mask.color}
              onChange={(color) => {
                onMoving(true)
                change({ color }, 'color')
              }}
              onSettle={() => {
                onMoving(false)
                onSettle()
              }}
            />
          )}
          {mask.circle && (
            <AmountSlider
              label={m.edit_mask_feather()}
              value={mask.circle.feather}
              neutral={50}
              min={0}
              disabled={false}
              onChange={(feather) => {
                onMoving(true)
                change({ circle: mask.circle && { ...mask.circle, feather } }, 'feather')
              }}
              onSettle={() => {
                onMoving(false)
                onSettle()
              }}
            />
          )}
          {MASK_AMOUNTS.map((name) => (
            <AmountSlider
              key={name}
              label={maskAmountName(name)}
              value={mask.adjustments?.[name] ?? 0}
              {...(name === 'exposure' && EXPOSURE_RANGE)}
              {...((name === 'temperature' || name === 'tint') && { track: TRACKS[name] })}
              disabled={false}
              onChange={(value) => {
                // Under the red of the area no change could be seen.
                onShowArea(false)
                change({ adjustments: { ...mask.adjustments, [name]: value } }, name)
              }}
              onSettle={onSettle}
            />
          ))}
        </section>
      )}
    </div>
  )
}

/** How the brush paints. */
function BrushControls({
  brush,
  onBrush,
  erasable = false,
  full = false,
}: {
  brush: Brush
  onBrush: (brush: Brush) => void
  /** Whether there is something to erase. */
  erasable?: boolean
  /** Whether no further stroke fits. */
  full?: boolean
}) {
  return (
    <div role="group" aria-label={m.edit_brush()} className="flex flex-col gap-2 border-y py-3">
      {erasable && (
        <ToggleGroup
          aria-label={m.edit_brush_switch()}
          variant="outline"
          size="sm"
          spacing={0}
          value={[brush.erases ? 'erase' : 'paint']}
          onValueChange={([value]) => value && onBrush({ ...brush, erases: value === 'erase' })}
          className="self-center"
        >
          <ToggleGroupItem value="paint">
            <BrushIcon data-icon="inline-start" />
            {m.edit_brush_paint()}
          </ToggleGroupItem>
          <ToggleGroupItem value="erase">
            <EraserIcon data-icon="inline-start" />
            {m.edit_brush_erase()}
          </ToggleGroupItem>
        </ToggleGroup>
      )}
      <AmountSlider
        label={m.edit_brush_size()}
        value={brush.size}
        neutral={NEW_BRUSH.size}
        min={BRUSH_SIZES[0]}
        max={BRUSH_SIZES[1]}
        disabled={false}
        onChange={(size) => onBrush({ ...brush, size })}
        onSettle={() => {}}
      />
      <AmountSlider
        label={m.edit_mask_feather()}
        value={brush.softness}
        neutral={NEW_BRUSH.softness}
        min={0}
        disabled={false}
        onChange={(softness) => onBrush({ ...brush, softness })}
        onSettle={() => {}}
      />
      {full && (
        <p role="alert" className="text-sm text-muted-foreground">
          {m.edit_brush_full()}
        </p>
      )}
    </div>
  )
}
