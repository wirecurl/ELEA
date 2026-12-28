import { SlidersHorizontalIcon } from 'lucide-react'
import type { ComponentProps, ReactNode } from 'react'

import { IconButton } from '@/components/icon-button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import {
  DETAIL,
  GRAIN,
  NOISE,
  RADII,
  SHARPNESS,
  VIGNETTE,
  withAmount,
  withGrain,
  withSharpness,
  withVignette,
} from '@/lib/adjustments'
import { AMOUNT_NAMES, GRAIN_NAMES, SHARPNESS_NAMES, VIGNETTE_NAMES } from '@/lib/setting-names'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import type { AdjustProps } from './light-controls'
import type { MagnifierTool } from './use-magnifier'

/** In pixels of the file. */
const RADIUS = { min: RADII[0], max: RADII[1], step: 0.1, largeStep: 0.5 }

export function DetailControls({
  adjustments,
  disabled,
  hasSharpness,
  magnifier,
  onAdjust,
  onSettle,
}: AdjustProps & {
  /** Whether the server knows sharpness and noise. */
  hasSharpness: boolean
  /** Shows what cannot be judged in a photo that is smaller than its pixels. */
  magnifier: Pick<MagnifierTool, 'show' | 'hold'>
}) {
  const sharpness = { ...SHARPNESS, ...adjustments.sharpness }
  const vignette = { ...VIGNETTE, ...adjustments.vignette }
  const grain = { ...GRAIN, ...adjustments.grain }
  const magnified: typeof onAdjust = (next, subject) => {
    onAdjust(next, subject)
    magnifier.show()
  }
  return (
    <div className="flex flex-col gap-2">
      {DETAIL.map((name) => (
        <AmountSlider
          key={name}
          label={AMOUNT_NAMES[name]()}
          value={adjustments[name] ?? 0}
          disabled={disabled}
          onChange={(value) => onAdjust(withAmount(adjustments, name, value), name)}
          onSettle={onSettle}
        />
      ))}
      {hasSharpness && (
        <div
          className="flex flex-col gap-2"
          onPointerDownCapture={({ target }) => {
            if (target instanceof Element && target.closest('[data-slot=slider]')) magnifier.hold()
          }}
        >
          <ShapedAmount
            label={SHARPNESS_NAMES.amount()}
            shapeLabel={m.edit_sharpness_shape()}
            value={sharpness.amount}
            min={0}
            disabled={disabled}
            onChange={(amount) => magnified(withSharpness(adjustments, { amount }), 'sharpness.amount')}
            onSettle={onSettle}
          >
            {(['radius', 'protection'] as const).map((part) => (
              <AmountSlider
                key={part}
                label={SHARPNESS_NAMES[part]()}
                value={sharpness[part]}
                neutral={SHARPNESS[part]}
                {...(part === 'radius' ? RADIUS : { min: 0 })}
                disabled={disabled || sharpness.amount === 0}
                onChange={(value) => magnified(withSharpness(adjustments, { [part]: value }), `sharpness.${part}`)}
                onSettle={onSettle}
              />
            ))}
          </ShapedAmount>
          {NOISE.map((name) => (
            <AmountSlider
              key={name}
              label={AMOUNT_NAMES[name]()}
              value={adjustments[name] ?? 0}
              min={0}
              disabled={disabled}
              onChange={(value) => magnified(withAmount(adjustments, name, value), name)}
              onSettle={onSettle}
            />
          ))}
        </div>
      )}
      <ShapedAmount
        label={VIGNETTE_NAMES.amount()}
        shapeLabel={m.edit_vignette_shape()}
        value={vignette.amount}
        disabled={disabled}
        onChange={(amount) => onAdjust(withVignette(adjustments, { amount }), 'vignette.amount')}
        onSettle={onSettle}
      >
        {(['midpoint', 'feather', 'roundness'] as const).map((part) => (
          <AmountSlider
            key={part}
            label={VIGNETTE_NAMES[part]()}
            value={vignette[part]}
            neutral={VIGNETTE[part]}
            {...(part !== 'roundness' && { min: 0 })}
            // Without a vignette there is no shape to see.
            disabled={disabled || vignette.amount === 0}
            onChange={(value) => onAdjust(withVignette(adjustments, { [part]: value }), `vignette.${part}`)}
            onSettle={onSettle}
          />
        ))}
      </ShapedAmount>
      <ShapedAmount
        label={GRAIN_NAMES.amount()}
        shapeLabel={m.edit_grain_shape()}
        value={grain.amount}
        min={0}
        disabled={disabled}
        onChange={(amount) => onAdjust(withGrain(adjustments, { amount }), 'grain.amount')}
        onSettle={onSettle}
      >
        {(['size', 'roughness'] as const).map((part) => (
          <AmountSlider
            key={part}
            label={GRAIN_NAMES[part]()}
            value={grain[part]}
            neutral={GRAIN[part]}
            min={0}
            disabled={disabled || grain.amount === 0}
            onChange={(value) => onAdjust(withGrain(adjustments, { [part]: value }), `grain.${part}`)}
            onSettle={onSettle}
          />
        ))}
      </ShapedAmount>
    </div>
  )
}

/** How strong something is, and behind a button what shape it has. */
function ShapedAmount({
  shapeLabel,
  children,
  ...amount
}: ComponentProps<typeof AmountSlider> & { shapeLabel: string; children: ReactNode }) {
  return (
    <Collapsible>
      <AmountSlider
        {...amount}
        labelEnd={
          <CollapsibleTrigger
            render={
              <IconButton
                size="icon-sm"
                label={shapeLabel}
                className="text-muted-foreground aria-expanded:bg-muted"
                onDoubleClick={(event) => event.stopPropagation()}
              />
            }
          >
            <SlidersHorizontalIcon />
          </CollapsibleTrigger>
        }
      />
      <CollapsibleContent className="flex flex-col gap-2 pt-2">{children}</CollapsibleContent>
    </Collapsible>
  )
}
