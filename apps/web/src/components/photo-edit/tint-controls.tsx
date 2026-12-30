import { Button } from '@/components/ui/button'
import type { TintRange } from '@/lib/api/schema.gen'
import { swatchOf } from '@/lib/color/tint'
import { NEW_TOLERANCE } from '@/lib/color/pick'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import { RangeSide } from './range-side'

/** The colour a mask is left in, and how different others may be. */
export function TintControls({
  range,
  canInvert,
  onChange,
  onSettle,
}: {
  range: TintRange
  canInvert: boolean
  onChange: (range: TintRange | undefined) => void
  onSettle: () => void
}) {
  return (
    <div role="group" aria-label={m.edit_mask_tint()} className="flex flex-col gap-2 border-y py-2">
      <div className="flex items-center gap-2">
        <span
          aria-hidden
          className="size-5 shrink-0 rounded-full ring-1 ring-border"
          style={{ backgroundColor: `rgb(${swatchOf(range).join(' ')})` }}
        />
        <span className="min-w-0 flex-1 truncate text-sm">{m.edit_mask_tint()}</span>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            onChange(undefined)
            onSettle()
          }}
        >
          {m.edit_mask_tint_remove()}
        </Button>
      </div>
      {canInvert && (
        <RangeSide
          label={m.edit_mask_tint_side()}
          only={m.edit_mask_tint_only()}
          but={m.edit_mask_tint_but()}
          inverted={range.inverted}
          onChange={(inverted) => {
            onChange({ ...range, inverted })
            onSettle()
          }}
        />
      )}
      <AmountSlider
        label={m.edit_mask_tolerance()}
        value={range.tolerance}
        neutral={NEW_TOLERANCE}
        min={0}
        disabled={false}
        onChange={(tolerance) => onChange({ ...range, tolerance })}
        onSettle={onSettle}
      />
    </div>
  )
}
