import type { Ref } from 'react'

import type { EditStyle } from '@/lib/api/schema.gen'
import { styleName } from '@/lib/presets'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'

/** How strong the chosen look or preset is. */
export function ChosenStyle({
  ref,
  style,
  notes,
  disabled,
  onStrength,
  onSettle,
  className,
  order,
}: {
  ref: Ref<HTMLDivElement>
  style: EditStyle
  /** What a preset does not do as its file says. */
  notes: readonly string[]
  disabled: boolean
  onStrength: (strength: number) => void
  onSettle: () => void
  className: string
  /** Its places in the grid of the looks, by the number of columns. */
  order: Readonly<Record<string, number>>
}) {
  const name = styleName(style)
  return (
    <div ref={ref} role="group" aria-label={name} style={order} className={className}>
      <span className="truncate text-sm leading-8 font-medium">{name}</span>
      <AmountSlider
        label={m.edit_look_strength()}
        value={style.strength}
        neutral={100}
        min={0}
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
