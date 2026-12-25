import { SlidersHorizontalIcon } from 'lucide-react'

import { IconButton } from '@/components/icon-button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { DETAIL, VIGNETTE, withAmount, withVignette } from '@/lib/adjustments'
import { AMOUNT_NAMES, VIGNETTE_NAMES } from '@/lib/setting-names'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import type { AdjustProps } from './light-controls'

export function DetailControls({ adjustments, disabled, onAdjust, onSettle }: AdjustProps) {
  const vignette = { ...VIGNETTE, ...adjustments.vignette }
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
      <Collapsible>
        <AmountSlider
          label={VIGNETTE_NAMES.amount()}
          labelEnd={
            <CollapsibleTrigger
              render={
                <IconButton
                  size="icon-sm"
                  label={m.edit_vignette_shape()}
                  className="text-muted-foreground aria-expanded:bg-muted"
                  onDoubleClick={(event) => event.stopPropagation()}
                />
              }
            >
              <SlidersHorizontalIcon />
            </CollapsibleTrigger>
          }
          value={vignette.amount}
          disabled={disabled}
          onChange={(amount) => onAdjust(withVignette(adjustments, { amount }), 'vignette.amount')}
          onSettle={onSettle}
        />
        <CollapsibleContent className="flex flex-col gap-2 pt-2">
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
        </CollapsibleContent>
      </Collapsible>
    </div>
  )
}
