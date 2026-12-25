import { SlidersHorizontalIcon } from 'lucide-react'
import type { ComponentProps, ReactNode } from 'react'

import { IconButton } from '@/components/icon-button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { DETAIL, GRAIN, VIGNETTE, withAmount, withGrain, withVignette } from '@/lib/adjustments'
import { AMOUNT_NAMES, GRAIN_NAMES, VIGNETTE_NAMES } from '@/lib/setting-names'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import type { AdjustProps } from './light-controls'

export function DetailControls({ adjustments, disabled, onAdjust, onSettle }: AdjustProps) {
  const vignette = { ...VIGNETTE, ...adjustments.vignette }
  const grain = { ...GRAIN, ...adjustments.grain }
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
