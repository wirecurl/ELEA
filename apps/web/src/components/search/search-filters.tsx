import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { cn } from 'cn'
import { ArchiveIcon, BookmarkPlusIcon, CalendarIcon, HeartIcon, XIcon } from 'lucide-react'
import { useState } from 'react'
import { de, enUS } from 'react-day-picker/locale'

import { CreateSmartAlbumDialog } from '@/components/albums/smart-album-dialog'
import { IconButton } from '@/components/icon-button'
import { KindToggle } from '@/components/kind-toggle'
import { PeopleFilter } from '@/components/search/people-filter'
import { ScopeSwitch } from '@/components/timeline/scope-switch'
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
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Toggle } from '@/components/ui/toggle'
import { useOptionFilter } from '@/hooks/use-option-filter'
import { ruleOfSearch } from '@/lib/album-rules'
import { dateOfDay, localDay } from '@/lib/album-links'
import { librariesQuery, peopleQuery, placesQuery } from '@/lib/api/endpoints'
import type { TimelineScope } from '@/lib/api/schema.gen'
import { formatDay } from '@/lib/format'
import { type PlaceOption, placeOptions } from '@/lib/places'
import type { SearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

/** The text of a date range, either end of which may be open. */
function datesLabel({ from, to }: SearchOf): string | undefined {
  if (from && to) return m.search_dates_range({ from: formatDay(from), to: formatDay(to) })
  if (from) return m.search_dates_from({ from: formatDay(from) })
  if (to) return m.search_dates_to({ to: formatDay(to) })
  return undefined
}

/** The filters of a search, each shown and set on its own: the library, the kind, favourites, the archive, the people,
 *  a place and when the assets were taken. */
export function SearchFilters({ search }: { search: SearchOf }) {
  const navigate = useNavigate()
  const [saving, setSaving] = useState(false)
  const scope = search.scope ?? 'all'
  const libraries = useQuery(librariesQuery)
  const places = useQuery(placesQuery(scope))
  const people = useQuery(peopleQuery(scope))
  const filterPlaces = useOptionFilter()
  const options = placeOptions(places.data ?? [])
  const chosenPlace = options.find((option) => option.value === search.place) ?? null

  const change = (next: SearchOf) =>
    void navigate({
      to: '/search',
      search: Object.fromEntries(Object.entries(next).filter(([, value]) => value !== undefined)),
      replace: true,
    })
  const set = (changes: Partial<SearchOf>) => change({ ...search, ...changes })

  const dates = datesLabel(search)
  const rule = ruleOfSearch(search)
  const filtered =
    search.kind !== undefined ||
    search.favourites === true ||
    search.archived === true ||
    search.place !== undefined ||
    search.people !== undefined ||
    dates !== undefined
  const locale = getLocale() === 'de' ? de : enUS

  return (
    <div className="flex items-start gap-1">
      {/* One row that phones swipe through, up to the edge of the screen or the icon; wider screens wrap it. */}
      <div
        className={cn(
          '-ml-4 flex min-w-0 flex-1 items-center gap-2 overflow-x-auto py-1 pl-4 [scrollbar-width:none] *:shrink-0 md:mx-0 md:flex-wrap md:overflow-visible md:px-0',
          !rule && '-mr-4 pr-4',
        )}
      >
        {libraries.data?.some((library) => library.kind === 'shared') && (
          <ScopeSwitch
            scope={scope}
            onChange={(next: TimelineScope) =>
              // Places and people differ between the libraries, so those chosen do not carry over.
              set({ scope: next === 'all' ? undefined : next, place: undefined, people: undefined })
            }
          />
        )}
        <KindToggle kind={search.kind} onChange={(kind) => set({ kind })} />
        <Toggle
          variant="outline"
          size="sm"
          pressed={search.favourites ?? false}
          onPressedChange={(pressed) => set({ favourites: pressed || undefined })}
        >
          <HeartIcon data-icon="inline-start" />
          {m.search_favourites()}
        </Toggle>
        <Toggle
          variant="outline"
          size="sm"
          pressed={search.archived ?? false}
          onPressedChange={(pressed) => set({ archived: pressed || undefined })}
        >
          <ArchiveIcon data-icon="inline-start" />
          {m.search_archived()}
        </Toggle>
        <PeopleFilter
          people={people.data?.people ?? []}
          sharedLibraryId={
            scope === 'all' ? libraries.data?.find((library) => library.kind === 'shared')?.id : undefined
          }
          chosen={search.people ?? []}
          onChange={(ids) => set({ people: ids.length === 0 ? undefined : ids })}
        />
        <Combobox
          items={options}
          filter={filterPlaces}
          value={chosenPlace}
          onValueChange={(option: PlaceOption | null) => set({ place: option?.value })}
        >
          <ComboboxInput
            aria-label={m.search_place()}
            placeholder={m.search_place_pick()}
            showClear
            className="h-8 w-48"
          />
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
        <div className="flex items-center">
          <Popover>
            <PopoverTrigger
              render={
                <Button variant={dates ? 'secondary' : 'outline'} size="sm" className={cn(dates && 'rounded-r-none')} />
              }
            >
              <CalendarIcon data-icon="inline-start" />
              {dates ?? m.search_dates()}
            </PopoverTrigger>
            <PopoverContent align="start" className="w-auto">
              <Calendar
                aria-label={m.search_dates()}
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
            </PopoverContent>
          </Popover>
          {dates && (
            <IconButton
              variant="secondary"
              size="icon-sm"
              className="rounded-l-none border-l border-background"
              label={m.search_remove_filter({ filter: dates })}
              onClick={() => set({ from: undefined, to: undefined })}
            >
              <XIcon />
            </IconButton>
          )}
        </div>
        {filtered && (
          <IconButton
            size="icon-sm"
            label={m.search_clear_filters()}
            onClick={() => change({ q: search.q, scope: search.scope })}
          >
            <XIcon />
          </IconButton>
        )}
      </div>
      {rule && (
        <IconButton label={m.smart_save_search()} className="mt-0.5" onClick={() => setSaving(true)}>
          <BookmarkPlusIcon />
        </IconButton>
      )}
      <CreateSmartAlbumDialog rule={rule} hasWords={search.q !== undefined} open={saving} onOpenChange={setSaving} />
    </div>
  )
}
