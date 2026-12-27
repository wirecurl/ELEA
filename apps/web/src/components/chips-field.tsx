import { Combobox as ComboboxPrimitive } from '@base-ui/react'
import { cn } from 'cn'
import { PlusIcon, UsersIcon, XIcon } from 'lucide-react'
import { useState } from 'react'

import { IconButton } from '@/components/icon-button'
import { Face } from '@/components/people/face'
import {
  Combobox,
  ComboboxChip,
  ComboboxChips,
  ComboboxChipsInput,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxItem,
  ComboboxList,
  useComboboxAnchor,
} from '@/components/ui/combobox'
import { useOptionFilter } from '@/hooks/use-option-filter'
import { m } from '@/paraglide/messages'

export interface ChipOption<Value extends string | number> {
  value: Value
  label: string
  /** What it is found by, where that is more than its label. */
  foundBy?: string
  /** The face to show for a person, `null` for one without; left out for anything else. */
  faceId?: string | null
  /** Marks what is in the shared library. */
  shared?: boolean
}

/** Chooses several of `options`, each shown as a chip that takes it out again. Where one can `create`, also others. */
export function ChipsField<Value extends string | number>({
  id,
  label,
  options,
  chosen,
  onChange,
  limit = Infinity,
  placeholder,
  more,
  empty,
  create,
  removeLabel = (filter) => m.search_remove_filter({ filter }),
  className,
  inputClassName,
}: {
  id?: string
  /** Names the field where no visible label does. */
  label?: string
  options: readonly ChipOption<Value>[]
  chosen: readonly ChipOption<Value>[]
  onChange: (values: Value[]) => void
  /** How many may be chosen. */
  limit?: number
  /** What the empty field says, and what it says beside those chosen. */
  placeholder: string
  more: string
  /** What the list says when nothing fits what was typed. */
  empty: string
  /** What was typed as an option of its own; nothing where there is one already or it cannot be one. */
  create?: (typed: string) => ChipOption<Value> | undefined
  /** Names the button that takes one of those chosen out again. */
  removeLabel?: (label: string) => string
  className?: string
  inputClassName?: string
}) {
  const anchor = useComboboxAnchor()
  const filter = useOptionFilter()
  const [typed, setTyped] = useState('')
  const created = create?.(typed)
  const full = chosen.length >= limit
  return (
    <Combobox
      multiple
      autoHighlight
      items={created ? [...options, created] : options}
      filter={(option: ChipOption<Value>, query) => option.value === created?.value || filter(option, query)}
      onInputValueChange={setTyped}
      value={[...chosen]}
      isItemEqualToValue={(item: ChipOption<Value>, value: ChipOption<Value>) => item.value === value.value}
      onValueChange={(next: ChipOption<Value>[]) => onChange(next.map((option) => option.value))}
    >
      <ComboboxChips ref={anchor} className={cn('min-h-8 py-1', className)}>
        {chosen.map((option) => (
          <ComboboxChip
            key={option.value}
            showRemove={false}
            aria-label={option.label}
            className={cn('pr-0', option.faceId !== undefined && 'pl-0.5')}
          >
            {option.faceId !== undefined && <Face id={option.faceId} className="size-4.5" />}
            <span className="max-w-40 truncate">{option.label}</span>
            <ComboboxPrimitive.ChipRemove
              render={<IconButton size="icon-xs" label={removeLabel(option.label)} />}
              className="-ml-1 opacity-50 hover:opacity-100"
            >
              <XIcon />
            </ComboboxPrimitive.ChipRemove>
          </ComboboxChip>
        ))}
        <ComboboxChipsInput
          id={id}
          aria-label={label}
          placeholder={chosen.length === 0 ? placeholder : more}
          className={inputClassName}
        />
      </ComboboxChips>
      <ComboboxContent anchor={anchor} className="data-[chips=true]:min-w-64">
        <ComboboxEmpty>{empty}</ComboboxEmpty>
        <ComboboxList>
          {(option: ChipOption<Value>) => (
            <ComboboxItem
              key={option.value}
              value={option}
              disabled={full && !chosen.some(({ value }) => value === option.value)}
            >
              {option.faceId !== undefined && <Face id={option.faceId} className="size-7" />}
              {option.value === created?.value && <PlusIcon aria-hidden className="text-muted-foreground" />}
              <span className="min-w-0 truncate">
                {option.value === created?.value ? m.chip_create({ name: option.label }) : option.label}
              </span>
              {option.shared && (
                <>
                  <UsersIcon aria-hidden className="text-muted-foreground" />
                  <span className="sr-only">{m.scope_shared()}</span>
                </>
              )}
            </ComboboxItem>
          )}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  )
}
