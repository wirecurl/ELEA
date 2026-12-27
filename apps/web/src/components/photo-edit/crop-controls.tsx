import { NumberField as NumberFieldPrimitive } from '@base-ui/react/number-field'
import {
  CaretsToAxisDashedVerticalIcon,
  RectangleHorizontalIcon,
  RectangleVerticalIcon,
  Rotate3dIcon,
  RotateCcwSquareIcon,
  RotateCwSquareIcon,
  WandSparklesIcon,
} from 'lucide-react'
import { useId } from 'react'

import { IconButton } from '@/components/icon-button'
import { ActionButton } from '@/components/selection/action-button'
import { NumberInput } from '@/components/number-input'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Input } from '@/components/ui/input'
import { Slider } from '@/components/ui/slider'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import {
  type Draft,
  hasOrientation,
  MAX_STRAIGHTEN,
  MAX_TILT,
  mirror,
  type Ratio,
  type Size,
  STRAIGHTEN_STEP,
  straightenTo,
  tiltOf,
  tiltTo,
  turn,
  withRatio,
  withUpright,
} from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

import { AmountSlider } from './amount-slider'
import { EDITOR_KEYS } from './editor-shortcuts'

const RATIOS: { value: Ratio; label: () => string }[] = [
  { value: 'free', label: m.edit_ratio_free },
  { value: 'original', label: m.edit_ratio_original },
  { value: 'square', label: m.edit_ratio_square },
  { value: '4:3', label: () => '4:3' },
  { value: '3:2', label: () => '3:2' },
  { value: '16:9', label: () => '16:9' },
]

const TILTS = [
  { way: 'vertical', label: m.edit_perspective_vertical },
  { way: 'horizontal', label: m.edit_perspective_horizontal },
] as const

/** Turns, mirrors, straightens and tilts the photo and cuts it to a ratio. */
export function CropControls({
  draft,
  size,
  onChange,
  onLevel,
  onSettle,
}: {
  draft: Draft | undefined
  size: Size | undefined
  onChange: (make: (draft: Draft, size: Size) => Draft, subject?: string) => void
  /** Straightens and tilts it by the lines in it. */
  onLevel: () => void
  onSettle: () => void
}) {
  const straighten = useId()
  const degrees = draft?.straighten ?? 0
  const setDegrees = (value: number) => onChange((current, whole) => straightenTo(current, whole, value), 'straighten')
  const tilt = draft && tiltOf(draft)
  const ratios = RATIOS.map(({ value, label }) => ({
    value,
    label: label(),
    // The photo may be too small to be cut to it.
    disabled: !draft || !size || (value !== draft.ratio && withRatio(draft, size, value) === draft),
  }))
  const upright = draft?.upright ? 'upright' : 'across'

  return (
    <div className="flex flex-wrap items-center justify-center gap-x-6 gap-y-2 lg:flex-col lg:items-stretch lg:gap-y-5">
      <div className="flex items-center gap-1 lg:justify-center" role="group" aria-label={m.edit_turn()}>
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
        <ActionButton
          label={m.edit_automatic()}
          shortcut={EDITOR_KEYS.level}
          icon={WandSparklesIcon}
          onClick={onLevel}
        />
      </div>
      <Collapsible className="flex max-w-md min-w-72 flex-1 flex-col lg:min-w-0">
        <div className="flex items-center gap-3">
          <span className="flex w-26 items-center gap-1">
            <span id={straighten} className="text-sm">
              {m.edit_straighten()}
            </span>
            <CollapsibleTrigger
              render={
                <IconButton
                  size="icon-sm"
                  label={m.edit_perspective()}
                  className="text-muted-foreground aria-expanded:bg-muted"
                />
              }
            >
              <Rotate3dIcon />
            </CollapsibleTrigger>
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
            onValueCommitted={onSettle}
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
            format={{
              style: 'unit',
              unit: 'degree',
              unitDisplay: 'narrow',
              maximumFractionDigits: 1,
              useGrouping: false,
            }}
            disabled={!draft}
            onValueChange={(value) => value !== null && setDegrees(value)}
            onValueCommitted={onSettle}
          >
            <NumberInput render={<Input className="w-19 text-right tabular-nums" />} aria-labelledby={straighten} />
          </NumberFieldPrimitive.Root>
        </div>
        <CollapsibleContent role="group" aria-label={m.edit_perspective()} className="flex flex-col gap-2 pt-2">
          {TILTS.map(({ way, label }) => (
            <AmountSlider
              key={way}
              label={label()}
              value={tilt?.[way] ?? 0}
              min={-MAX_TILT}
              max={MAX_TILT}
              disabled={!draft}
              onChange={(value) =>
                onChange((current, whole) => tiltTo(current, whole, way, value), `perspective.${way}`)
              }
              onSettle={onSettle}
              // In line with the row above.
              className="grid-cols-[6.5rem_minmax(0,1fr)_4.75rem] gap-3"
            />
          ))}
        </CollapsibleContent>
      </Collapsible>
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
            <ToggleGroupItem key={value} value={value} disabled={disabled} className="max-sm:px-2.5 lg:px-2.5!">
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
