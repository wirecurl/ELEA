import { MoveVerticalIcon, PipetteIcon } from 'lucide-react'
import { useState } from 'react'

import { IconButton } from '@/components/icon-button'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { COLOUR, withAmount, withGrading, withRange, withTone } from '@/lib/adjustments'
import { DEFAULT_BLENDING, RANGES, type RangeName, TONES, type ToneName, wheelColor } from '@/lib/color/color'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import { EditSection } from './edit-section'
import { EDITOR_KEYS } from './editor-shortcuts'
import type { AdjustProps } from './light-controls'
import { css, gradient, TRACKS } from './slider-ranges'
import { type AimTool, RANGE_PARTS, type RangePart } from './use-aim'
import type { WhitePicker } from './use-white-picker'
import { AMOUNT_NAMES, RANGE_NAMES, TONE_NAMES } from '@/lib/setting-names'

/** Where the ranges lie on the colour wheel. */
const RANGE_DEGREES: Record<RangeName, number> = {
  red: 0,
  orange: 30,
  yellow: 60,
  green: 120,
  aqua: 180,
  blue: 240,
  purple: 270,
  magenta: 300,
}

const RANGE_PART_NAMES: Record<RangePart, () => string> = {
  hue: m.edit_hue,
  saturation: m.edit_saturation,
  luminance: m.edit_luminance,
}

const WHEEL = gradient(...[0, 60, 120, 180, 240, 300, 360].map((degrees) => css(wheelColor(degrees), 0.8)))
const DARK = 'rgb(20 20 20)'
const LIGHT = 'rgb(240 240 240)'

/** The degrees of the ranges beside one on the wheel. */
function beside(name: RangeName): [number, number] {
  const index = RANGES.indexOf(name)
  const at = (other: number) => RANGE_DEGREES[RANGES[(other + RANGES.length) % RANGES.length]]
  return [at(index - 1), at(index + 1)]
}

export function ColourControls({
  adjustments,
  disabled,
  white,
  aim,
  onAdjust,
  onSettle,
}: AdjustProps & {
  white: Pick<WhitePicker, 'isOn' | 'toggle'>
  aim: Omit<AimTool, 'begin' | 'move' | 'end' | 'stop' | 'aimed'>
}) {
  const { range, setRange } = aim
  const [tone, setTone] = useState<ToneName>('shadows')
  const { ranges, grading } = adjustments
  const { hue = 0, saturation = 0, luminance = 0 } = ranges?.[range] ?? {}
  const tint = { hue: 0, saturation: 0, luminance: 0, ...grading?.[tone] }
  const common = { disabled, onSettle }
  const degrees = RANGE_DEGREES[range]
  const [before, after] = beside(range)
  const colour = wheelColor(degrees)
  const reset = (field: 'ranges' | 'grading') => () => {
    onAdjust({ ...adjustments, [field]: undefined }, field)
    onSettle()
  }

  return (
    <div className="flex flex-col gap-2">
      {COLOUR.map((name) => (
        <AmountSlider
          key={name}
          label={AMOUNT_NAMES[name]()}
          labelEnd={
            name === 'temperature' && (
              <IconButton
                size="icon-sm"
                label={m.edit_white_pick()}
                shortcut={EDITOR_KEYS.white}
                aria-pressed={white.isOn}
                disabled={disabled}
                className="text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground"
                onClick={white.toggle}
                onDoubleClick={(event) => event.stopPropagation()}
              >
                <PipetteIcon />
              </IconButton>
            )
          }
          value={adjustments[name] ?? 0}
          track={TRACKS[name]}
          onChange={(value) => onAdjust(withAmount(adjustments, name, value), name)}
          {...common}
        />
      ))}
      <EditSection
        name={m.edit_ranges()}
        changed={ranges !== undefined}
        onReset={reset('ranges')}
        beside={
          <IconButton
            label={m.edit_aim()}
            aria-pressed={aim.isOn}
            disabled={disabled}
            className="text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground"
            onClick={aim.toggle}
          >
            <MoveVerticalIcon />
          </IconButton>
        }
      >
        <ToggleGroup
          aria-label={m.edit_ranges()}
          value={[range]}
          onValueChange={([picked]) => {
            const next = RANGES.find((name) => name === picked)
            if (next) setRange(next)
          }}
          spacing={0}
          className="w-full justify-between"
        >
          {RANGES.map((name) => (
            <ToggleGroupItem
              key={name}
              value={name}
              aria-label={RANGE_NAMES[name]()}
              title={RANGE_NAMES[name]()}
              className="size-9 min-w-0 rounded-full! p-0!"
            >
              <span
                aria-hidden
                className="size-5 rounded-full ring-1 ring-border"
                style={{ backgroundColor: css(wheelColor(RANGE_DEGREES[name]), 0.85) }}
              />
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        {aim.isOn && (
          <ToggleGroup
            aria-label={m.edit_aim()}
            value={[aim.part]}
            onValueChange={([picked]) => {
              const next = RANGE_PARTS.find((name) => name === picked)
              if (next) aim.setPart(next)
            }}
            spacing={0}
            size="sm"
            className="max-w-full overflow-x-auto p-0.5"
          >
            {RANGE_PARTS.map((name) => (
              <ToggleGroupItem key={name} value={name}>
                {RANGE_PART_NAMES[name]()}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        )}
        <AmountSlider
          label={m.edit_hue()}
          value={hue}
          track={gradient(...[before, degrees, after].map((at) => css(wheelColor(at), 0.8)))}
          onChange={(value) => onAdjust(withRange(adjustments, range, { hue: value }), `ranges.${range}.hue`)}
          {...common}
        />
        <AmountSlider
          label={m.edit_saturation()}
          value={saturation}
          track={gradient(css(colour, 0), css(colour, 0.9))}
          onChange={(value) =>
            onAdjust(withRange(adjustments, range, { saturation: value }), `ranges.${range}.saturation`)
          }
          {...common}
        />
        <AmountSlider
          label={m.edit_luminance()}
          value={luminance}
          track={gradient(DARK, css(colour, 0.8), LIGHT)}
          onChange={(value) =>
            onAdjust(withRange(adjustments, range, { luminance: value }), `ranges.${range}.luminance`)
          }
          {...common}
        />
      </EditSection>
      <EditSection name={m.edit_grading()} changed={grading !== undefined} onReset={reset('grading')}>
        <ToggleGroup
          aria-label={m.edit_grading()}
          value={[tone]}
          onValueChange={([picked]) => {
            const next = TONES.find((name) => name === picked)
            if (next) setTone(next)
          }}
          spacing={0}
          size="sm"
          className="max-w-full overflow-x-auto p-0.5"
        >
          {TONES.map((name) => (
            <ToggleGroupItem key={name} value={name}>
              {TONE_NAMES[name]()}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <AmountSlider
          label={m.edit_hue()}
          value={tint.hue}
          min={0}
          max={360}
          track={WHEEL}
          onChange={(value) => onAdjust(withTone(adjustments, tone, { hue: value }), `grading.${tone}.hue`)}
          {...common}
        />
        <AmountSlider
          label={m.edit_saturation()}
          value={tint.saturation}
          min={0}
          track={gradient(css(colour, 0), css(wheelColor(tint.hue), 0.9))}
          onChange={(value) =>
            onAdjust(withTone(adjustments, tone, { saturation: value }), `grading.${tone}.saturation`)
          }
          {...common}
        />
        <AmountSlider
          label={m.edit_luminance()}
          value={tint.luminance}
          track={gradient(DARK, LIGHT)}
          onChange={(value) => onAdjust(withTone(adjustments, tone, { luminance: value }), `grading.${tone}.luminance`)}
          {...common}
        />
        <AmountSlider
          label={m.edit_balance()}
          value={grading?.balance ?? 0}
          onChange={(value) => onAdjust(withGrading(adjustments, { balance: value }), 'grading.balance')}
          {...common}
        />
        <AmountSlider
          label={m.edit_blending()}
          value={grading?.blending ?? DEFAULT_BLENDING}
          neutral={DEFAULT_BLENDING}
          min={0}
          onChange={(value) => onAdjust(withGrading(adjustments, { blending: value }), 'grading.blending')}
          {...common}
        />
      </EditSection>
    </div>
  )
}
