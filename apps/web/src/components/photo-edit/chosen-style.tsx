import type { ReactNode, Ref } from 'react'

import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'

/** How strong what is chosen is: a look, a preset or an improvement. */
export function ChosenStyle({
  ref,
  name,
  strength,
  neutral = 100,
  min = 0,
  notes = [],
  action,
  disabled,
  onStrength,
  onSettle,
  className,
  order,
}: {
  ref: Ref<HTMLDivElement>
  name: string
  strength: number
  /** What it is set back to. */
  neutral?: number
  min?: number
  /** What a preset does not do as its file says. */
  notes?: readonly string[]
  /** What else there is to do, at the end of the line of its name. */
  action?: ReactNode
  disabled: boolean
  onStrength: (strength: number) => void
  onSettle: () => void
  className: string
  /** Its places in the grid of the tiles, by the number of columns. */
  order?: Readonly<Record<string, number>>
}) {
  return (
    <div ref={ref} role="group" aria-label={name} style={order} className={className}>
      <div className="flex min-h-8 items-center justify-between gap-2">
        <span className="truncate text-sm font-medium">{name}</span>
        {action}
      </div>
      <AmountSlider
        label={m.edit_look_strength()}
        value={strength}
        neutral={neutral}
        min={min}
        disabled={disabled}
        onChange={onStrength}
        onSettle={onSettle}
        className="grid-cols-[auto_minmax(0,1fr)_3.75rem]"
      />
      {notes.map((note) => (
        <p key={note} className="text-xs text-pretty text-muted-foreground">
          {note}
        </p>
      ))}
    </div>
  )
}
