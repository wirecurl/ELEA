import { NumberField as NumberFieldPrimitive } from '@base-ui/react/number-field'
import { cn } from 'cn'
import { type ReactNode, useId } from 'react'

import { NumberInput } from '@/components/number-input'
import { Input } from '@/components/ui/input'
import { Slider } from '@/components/ui/slider'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

/**
 * A slider with its name and a field for the number. A double click on either, or Delete on the slider, sets it back to
 * `neutral`. `track` is what the ends of the slider stand for, as a CSS image.
 */
export function AmountSlider({
  label,
  labelEnd,
  value,
  neutral = 0,
  min = -100,
  max = 100,
  step = 1,
  largeStep = 10,
  track,
  disabled,
  onChange,
  onSettle,
  className,
}: {
  label: string
  /** A small button behind the name. */
  labelEnd?: ReactNode
  value: number
  neutral?: number
  min?: number
  max?: number
  step?: number
  largeStep?: number
  track?: string
  disabled: boolean
  onChange: (value: number) => void
  /** Follows the last change of a drag, and every other change. */
  onSettle: () => void
  className?: string
}) {
  const id = useId()
  const reset = () => {
    onChange(neutral)
    onSettle()
  }
  const digits = step < 1 ? 2 : 0
  return (
    <div
      className={cn('grid grid-cols-[7rem_minmax(0,1fr)_3.75rem] items-center gap-2.5', className)}
      onDoubleClick={reset}
    >
      <span className="flex min-w-0 items-center gap-1">
        <span id={id} title={m.edit_neutral({ name: label })} className="truncate text-sm select-none">
          {label}
        </span>
        {labelEnd}
      </span>
      <Slider
        aria-labelledby={id}
        value={[value]}
        min={min}
        max={max}
        step={step}
        largeStep={largeStep}
        disabled={disabled}
        onValueChange={(next) => onChange([next].flat()[0] ?? neutral)}
        onValueCommitted={onSettle}
        onKeyDown={(event) => {
          if (event.key !== 'Delete' && event.key !== 'Backspace') return
          event.preventDefault()
          reset()
        }}
        className={cn(
          // Filled from its left end, zero would look like half of something.
          '**:data-[slot=slider-range]:bg-transparent',
          track && '**:data-[slot=slider-track]:bg-(image:--track)',
        )}
        style={{ '--track': track }}
      />
      <NumberFieldPrimitive.Root
        value={value}
        min={min}
        max={max}
        step={step}
        largeStep={largeStep}
        locale={getLocale()}
        format={{ maximumFractionDigits: digits, useGrouping: false, signDisplay: min < 0 ? 'exceptZero' : 'auto' }}
        disabled={disabled}
        // An emptied field sets it back.
        onValueChange={(next) => onChange(next ?? neutral)}
        onValueCommitted={onSettle}
      >
        <NumberInput
          render={<Input className="h-8 px-2 text-right tabular-nums" />}
          aria-labelledby={id}
          // The field itself only tells when it is left.
          onKeyDown={(event) => event.key === 'Enter' && onSettle()}
          onDoubleClick={(event) => event.stopPropagation()}
        />
      </NumberFieldPrimitive.Root>
    </div>
  )
}
