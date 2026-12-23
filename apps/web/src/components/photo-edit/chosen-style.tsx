import { EllipsisIcon } from 'lucide-react'
import type { Ref } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { isNeutral } from '@/lib/adjustments'
import type { EditStyle } from '@/lib/api/schema.gen'
import { styleName } from '@/lib/presets'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'

/** How strong the chosen look or preset is, and whether it is fitted to the photo. */
export function ChosenStyle({
  ref,
  style,
  notes,
  disabled,
  onStrength,
  onSettle,
  onExact,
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
  /** Missing while it cannot be fitted. */
  onExact: ((exact: boolean) => void) | undefined
  className: string
  /** Its places in the grid of the looks, by the number of columns. */
  order: Readonly<Record<string, number>>
}) {
  const name = styleName(style)
  const exact = style.exact ?? false
  return (
    <div ref={ref} role="group" aria-label={name} style={order} className={className}>
      <div className="flex min-h-8 items-center gap-2">
        <span className="min-w-0 flex-1 truncate text-sm font-medium">{name}</span>
        {exact && <Badge variant="outline">{m.edit_look_exact()}</Badge>}
        {!isNeutral(style.adjustments) && (
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button variant="ghost" size="icon-sm" aria-label={m.edit_look_menu({ name })} disabled={disabled} />
              }
            >
              <EllipsisIcon />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-72">
              <DropdownMenuCheckboxItem
                checked={exact}
                disabled={!onExact}
                closeOnClick
                onCheckedChange={(next) => onExact?.(next)}
              >
                <span className="flex flex-col gap-0.5">
                  {m.edit_look_exact()}
                  <span className="text-xs font-normal text-pretty text-muted-foreground">
                    {m.edit_look_exact_hint()}
                  </span>
                </span>
              </DropdownMenuCheckboxItem>
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </div>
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
