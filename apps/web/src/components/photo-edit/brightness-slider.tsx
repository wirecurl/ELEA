import { type ReactNode, useId } from 'react'

import { Slider } from '@/components/ui/slider'
import type { BrightnessRange } from '@/lib/api/schema.gen'
import { MAX_AMOUNT } from '@/lib/adjustments'
import { ALL_BRIGHTNESS } from '@/lib/masks'
import { m } from '@/paraglide/messages'

/**
 * A slider with two thumbs for how bright the photo has to be where a mask is, or must not be. All of it is no range,
 * unless it is to leave nothing.
 */
export function BrightnessSlider({
  range = ALL_BRIGHTNESS,
  labelEnd,
  onChange,
  onSettle,
}: {
  range: BrightnessRange | undefined
  /** A small button behind the name. */
  labelEnd: ReactNode
  onChange: (range: BrightnessRange | undefined) => void
  onSettle: () => void
}) {
  const id = useId()
  const { low, high, inverted } = range
  const reset = () => {
    onChange(undefined)
    onSettle()
  }
  return (
    <div className="grid grid-cols-[7rem_minmax(0,1fr)_3.75rem] items-center gap-2.5" onDoubleClick={reset}>
      <span className="flex min-w-0 items-center gap-1">
        <span
          id={id}
          title={m.edit_neutral({ name: m.edit_mask_brightness() })}
          className="text-sm leading-tight text-pretty select-none"
        >
          {m.edit_mask_brightness()}
        </span>
        {labelEnd}
      </span>
      <Slider
        aria-labelledby={id}
        value={[low, high]}
        min={0}
        max={MAX_AMOUNT}
        largeStep={10}
        thumbText={(value, index) =>
          index === 0 ? m.edit_mask_brightness_from({ value }) : m.edit_mask_brightness_to({ value })
        }
        onValueChange={(next) => {
          const [from, to] = [next].flat()
          onChange(from === 0 && to === MAX_AMOUNT && !inverted ? undefined : { ...range, low: from, high: to })
        }}
        onValueCommitted={onSettle}
        onKeyDown={(event) => {
          if (event.key !== 'Delete' && event.key !== 'Backspace') return
          event.preventDefault()
          reset()
        }}
        className="**:data-[slot=slider-range]:bg-transparent **:data-[slot=slider-track]:bg-linear-to-r **:data-[slot=slider-track]:from-black **:data-[slot=slider-track]:to-white"
      />
      <span className="text-right text-sm whitespace-nowrap tabular-nums">
        {m.edit_mask_brightness_range({ low: Math.round(low), high: Math.round(high) })}
      </span>
    </div>
  )
}
