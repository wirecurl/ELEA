import { Combobox as ComboboxPrimitive } from '@base-ui/react'
import { UsersIcon, XIcon } from 'lucide-react'

import { Face } from '@/components/people/face'
import { Button } from '@/components/ui/button'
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
import type { PersonSummary } from '@/lib/api/schema.gen'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

interface PersonOption {
  value: string
  label: string
  person: PersonSummary | undefined
}

/**
 * The people every photo found has to show. Photos show the people of their own library, so once somebody is chosen
 * only the others of that library are offered.
 */
export function PeopleFilter({
  people,
  sharedLibraryId,
  chosen,
  onChange,
}: {
  people: readonly PersonSummary[]
  /** Set when people of both libraries are offered, which marks those of the shared one. */
  sharedLibraryId: string | undefined
  chosen: readonly string[]
  onChange: (ids: string[]) => void
}) {
  const anchor = useComboboxAnchor()
  const byId = new Map(people.map((person) => [person.id, person]))
  const optionOf = (id: string): PersonOption => {
    const person = byId.get(id)
    return { value: id, label: personName(person ?? {}), person }
  }
  const values = chosen.map(optionOf)
  const libraryId = values.find((option) => option.person)?.person?.libraryId
  const options = people
    .filter((person) => person.name != null && !person.hidden)
    .filter((person) => libraryId === undefined || person.libraryId === libraryId)
    .map((person) => optionOf(person.id))
  if (options.length === 0 && values.length === 0) return null

  return (
    <Combobox
      multiple
      autoHighlight
      items={options}
      value={values}
      isItemEqualToValue={(item: PersonOption, value: PersonOption) => item.value === value.value}
      onValueChange={(next: PersonOption[]) => onChange(next.map((option) => option.value))}
    >
      <ComboboxChips ref={anchor} className="min-h-8 flex-nowrap py-1 md:max-w-full md:flex-wrap">
        {values.map((option) => (
          <ComboboxChip key={option.value} showRemove={false} aria-label={option.label} className="pr-0 pl-0.5">
            <Face id={option.person?.coverFaceId} className="size-4.5" />
            <span className="max-w-40 truncate">{option.label}</span>
            <ComboboxPrimitive.ChipRemove
              render={<Button variant="ghost" size="icon-xs" />}
              aria-label={m.search_remove_filter({ filter: option.label })}
              className="-ml-1 opacity-50 hover:opacity-100"
            >
              <XIcon />
            </ComboboxPrimitive.ChipRemove>
          </ComboboxChip>
        ))}
        <ComboboxChipsInput
          aria-label={m.search_people()}
          placeholder={values.length === 0 ? m.search_people_pick() : m.search_people_more()}
          className="w-28 flex-none"
        />
      </ComboboxChips>
      <ComboboxContent anchor={anchor} className="data-[chips=true]:min-w-64">
        <ComboboxEmpty>{m.person_none_found()}</ComboboxEmpty>
        <ComboboxList>
          {(option: PersonOption) => (
            <ComboboxItem key={option.value} value={option}>
              <Face id={option.person?.coverFaceId} className="size-7" />
              <span className="min-w-0 truncate">{option.label}</span>
              {option.person?.libraryId === sharedLibraryId && (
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
