import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { SlidersHorizontalIcon, XIcon } from 'lucide-react'
import { useId } from 'react'
import { de, enUS } from 'react-day-picker/locale'

import { ScopeSwitch } from '@/components/timeline/scope-switch'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Calendar } from '@/components/ui/calendar'
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '@/components/ui/combobox'
import { Field, FieldGroup, FieldLabel, FieldTitle } from '@/components/ui/field'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { dateOfDay, localDay } from '@/lib/album-links'
import { librariesQuery, placesQuery } from '@/lib/api/endpoints'
import type { AssetKind, TimelineScope } from '@/lib/api/schema.gen'
import { formatDay, formatPlace } from '@/lib/format'
import type { SearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

type Kind = AssetKind | 'all'

const KINDS: { value: Kind; label: () => string }[] = [
  { value: 'all', label: m.search_kind_all },
  { value: 'image', label: m.search_kind_image },
  { value: 'video', label: m.search_kind_video },
]

interface PlaceOption {
  value: number
  label: string
}

type Filter = 'kind' | 'favourites' | 'archived' | 'place' | 'dates'

/** The text of a date range, either end of which may be open. */
function datesLabel({ from, to }: SearchOf): string | undefined {
  if (from && to) return m.search_dates_range({ from: formatDay(from), to: formatDay(to) })
  if (from) return m.search_dates_from({ from: formatDay(from) })
  if (to) return m.search_dates_to({ to: formatDay(to) })
  return undefined
}

/** The filters of a search: the library, a popover to set them, and a chip for each one set, to remove it. */
export function SearchFilters({ search }: { search: SearchOf }) {
  const navigate = useNavigate()
  const id = useId()
  const scope = search.scope ?? 'all'
  const libraries = useQuery(librariesQuery)
  const places = useQuery(placesQuery(scope))
  const placeOptions: PlaceOption[] = (places.data ?? []).map(({ place }) => ({
    value: place.id,
    label: formatPlace(place),
  }))
  const chosenPlace = placeOptions.find((option) => option.value === search.place) ?? null

  const change = (next: SearchOf) =>
    void navigate({
      to: '/search',
      search: Object.fromEntries(Object.entries(next).filter(([, value]) => value !== undefined)),
      replace: true,
    })
  const set = (changes: Partial<SearchOf>) => change({ ...search, ...changes })
  const remove = (filter: Filter) =>
    set(filter === 'dates' ? { from: undefined, to: undefined } : { [filter]: undefined })

  const chips: { filter: Filter; label: string }[] = []
  if (search.kind)
    chips.push({ filter: 'kind', label: search.kind === 'image' ? m.search_kind_image() : m.search_kind_video() })
  if (search.favourites) chips.push({ filter: 'favourites', label: m.search_favourites() })
  if (search.archived) chips.push({ filter: 'archived', label: m.search_archived() })
  if (search.place !== undefined) chips.push({ filter: 'place', label: chosenPlace?.label ?? m.search_place() })
  const dates = datesLabel(search)
  if (dates) chips.push({ filter: 'dates', label: dates })

  const kinds = KINDS.map((kind) => ({ value: kind.value, label: kind.label() }))
  const locale = getLocale() === 'de' ? de : enUS

  return (
    <div className="flex flex-wrap items-center gap-2">
      {libraries.data?.some((library) => library.kind === 'shared') && (
        <ScopeSwitch
          scope={scope}
          onChange={(next: TimelineScope) =>
            // Places differ between the libraries, so a chosen one does not carry over.
            set({ scope: next === 'all' ? undefined : next, place: undefined })
          }
        />
      )}
      <Popover>
        <PopoverTrigger render={<Button variant="outline" size="sm" />}>
          <SlidersHorizontalIcon data-icon="inline-start" />
          {m.search_filters()}
        </PopoverTrigger>
        <PopoverContent align="start" className="w-72">
          <FieldGroup className="gap-4">
            <Field>
              <FieldLabel htmlFor={`${id}-kind`}>{m.search_kind()}</FieldLabel>
              <Select
                items={kinds}
                value={search.kind ?? 'all'}
                onValueChange={(value) => set({ kind: value === 'image' || value === 'video' ? value : undefined })}
              >
                <SelectTrigger id={`${id}-kind`} className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {kinds.map((kind) => (
                    <SelectItem key={kind.value} value={kind.value}>
                      {kind.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel htmlFor={`${id}-place`}>{m.search_place()}</FieldLabel>
              <Combobox
                items={placeOptions}
                value={chosenPlace}
                onValueChange={(option: PlaceOption | null) => set({ place: option?.value })}
              >
                <ComboboxInput id={`${id}-place`} placeholder={m.search_place_pick()} showClear />
                <ComboboxContent>
                  <ComboboxEmpty>{m.search_place_empty()}</ComboboxEmpty>
                  <ComboboxList>
                    {(option: PlaceOption) => (
                      <ComboboxItem key={option.value} value={option}>
                        {option.label}
                      </ComboboxItem>
                    )}
                  </ComboboxList>
                </ComboboxContent>
              </Combobox>
            </Field>
            <Field orientation="horizontal">
              <Switch
                id={`${id}-favourites`}
                checked={search.favourites ?? false}
                onCheckedChange={(checked) => set({ favourites: checked || undefined })}
              />
              <FieldLabel htmlFor={`${id}-favourites`}>{m.search_favourites()}</FieldLabel>
            </Field>
            <Field orientation="horizontal">
              <Switch
                id={`${id}-archived`}
                checked={search.archived ?? false}
                onCheckedChange={(checked) => set({ archived: checked || undefined })}
              />
              <FieldLabel htmlFor={`${id}-archived`}>{m.search_archived()}</FieldLabel>
            </Field>
            <Field>
              <FieldTitle id={`${id}-dates`}>{m.search_dates()}</FieldTitle>
              <Calendar
                aria-labelledby={`${id}-dates`}
                mode="range"
                locale={locale}
                className="p-0"
                selected={{
                  from: search.from ? dateOfDay(search.from) : undefined,
                  to: search.to ? dateOfDay(search.to) : undefined,
                }}
                defaultMonth={search.from ? dateOfDay(search.from) : undefined}
                onSelect={(range) =>
                  set({
                    from: range?.from ? localDay(range.from) : undefined,
                    to: range?.to ? localDay(range.to) : undefined,
                  })
                }
              />
            </Field>
          </FieldGroup>
        </PopoverContent>
      </Popover>
      {chips.map((chip) => (
        <Badge key={chip.filter} variant="secondary" className="h-8 gap-1 pr-1 text-sm">
          {chip.label}
          <Button
            variant="ghost"
            size="icon-xs"
            className="rounded-full"
            aria-label={m.search_remove_filter({ filter: chip.label })}
            onClick={() => remove(chip.filter)}
          >
            <XIcon />
          </Button>
        </Badge>
      ))}
      {chips.length > 1 && (
        <Button variant="ghost" size="sm" onClick={() => change({ q: search.q, scope: search.scope })}>
          {m.search_clear_filters()}
        </Button>
      )}
    </div>
  )
}
