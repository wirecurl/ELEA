import type { Adjustments } from '@/lib/api/schema.gen'
import { LIGHT, MAX_EXPOSURE, withAmount } from '@/lib/adjustments'

import { AmountSlider } from './amount-slider'
import { AMOUNT_NAMES } from '@/lib/setting-names'
import { ToneCurve } from './tone-curve'

/** What every group of controls gets: the settings, and how to change them. */
export interface AdjustProps {
  adjustments: Adjustments
  disabled: boolean
  /** `subject` is what was changed: changes of the same thing in a row are one step. */
  onAdjust: (adjustments: Adjustments, subject: string) => void
  onSettle: () => void
}

/** In stops. */
const EXPOSURE_RANGE = { min: -MAX_EXPOSURE, max: MAX_EXPOSURE, step: 0.05, largeStep: 0.5 }

export function LightControls({ adjustments, disabled, onAdjust, onSettle }: AdjustProps) {
  return (
    <div className="flex flex-col gap-2">
      {LIGHT.map((name) => (
        <AmountSlider
          key={name}
          label={AMOUNT_NAMES[name]()}
          value={adjustments[name] ?? 0}
          {...(name === 'exposure' && EXPOSURE_RANGE)}
          {...(name === 'evenLight' && { min: 0 })}
          disabled={disabled}
          onChange={(value) => onAdjust(withAmount(adjustments, name, value), name)}
          onSettle={onSettle}
        />
      ))}
      <ToneCurve adjustments={adjustments} disabled={disabled} onAdjust={onAdjust} onSettle={onSettle} />
    </div>
  )
}
