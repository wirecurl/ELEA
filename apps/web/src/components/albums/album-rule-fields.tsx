import { useQuery } from '@tanstack/react-query'
import { ChevronRightIcon, HeartIcon, XIcon } from 'lucide-react'
import { type ReactNode, useId, useState } from 'react'

import { type ChipOption, ChipsField } from '@/components/chips-field'
import { CollectionSelect } from '@/components/collection-select'
import { DatePicker } from '@/components/date-picker'
import { IconButton } from '@/components/icon-button'
import { KindToggle } from '@/components/kind-toggle'
import { NumberField } from '@/components/number-field'
import { ScopeSwitch } from '@/components/albums/scope-switch'
import { StarPicker } from '@/components/star-rating'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel, FieldTitle } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Toggle } from '@/components/ui/toggle'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { MAX_ENTRIES, type RuleDraft, type TimeDraft, type TimeMode, timeError } from '@/lib/album-rules'
import {
  albumsQuery,
  camerasQuery,
  keywordsQuery,
  librariesQuery,
  peopleQuery,
  placesQuery,
  userNamesQuery,
} from '@/lib/api/endpoints'
import type { PeopleMatch, PersonSummary, RuleCamera } from '@/lib/api/schema.gen'
import { FIRST_YEAR } from '@/lib/capture-time'
import { cameraName } from '@/lib/duplicates/facts'
import { keywordOptions } from '@/lib/keywords'
import { placeOptions } from '@/lib/places'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

const cameraKey = ({ make, model }: RuleCamera) => JSON.stringify([make ?? null, model])

/** Those with a name, each once: somebody of the same name in both libraries is one person to a rule. */
function namedPeople(people: readonly PersonSummary[]): PersonSummary[] {
  const names = new Set<string>()
  return people.filter(({ name, hidden }) => {
    if (name == null || hidden || names.has(name)) return false
    names.add(name)
    return true
  })
}

/** The criteria of a smart album, the usual ones first and the rest folded away unless one of them is set. */
export function AlbumRuleFields({
  draft,
  onChange,
  asked,
}: {
  draft: RuleDraft
  onChange: (draft: RuleDraft) => void
  /** Whether the user tried to go on, which tells them what is missing. */
  asked: boolean
}) {
  const people = useQuery(peopleQuery('all')).data?.people ?? []
  const places = useQuery(placesQuery('all')).data ?? []
  const libraries = useQuery(librariesQuery).data ?? []
  const cameras = useQuery(camerasQuery).data ?? []
  const keywords = useQuery(keywordsQuery).data ?? []
  const users = useQuery(userNamesQuery).data ?? []
  const albums = useQuery(albumsQuery).data ?? []
  const collectionId = useId()
  const [more] = useState(
    () =>
      draft.collection !== undefined ||
      draft.rating !== undefined ||
      draft.keywords.length > 0 ||
      draft.cameras.length > 0 ||
      draft.contributors.length > 0 ||
      draft.albums.length > 0 ||
      draft.withoutPeople.length > 0 ||
      draft.withoutPlaces.length > 0,
  )
  const set = (changes: Partial<RuleDraft>) => onChange({ ...draft, ...changes })

  const personOptions = namedPeople(people).map((person) => ({
    value: person.id,
    label: personName(person),
    faceId: person.coverFaceId ?? null,
  }))
  // Somebody without a name or of the other library may be among those chosen, though not among those to choose.
  const anyPerson = people.map((person) => ({
    value: person.id,
    label: personName(person),
    faceId: person.coverFaceId ?? null,
  }))
  const toChoose = placeOptions(places)
  const camerasByKey = new Map(
    [...cameras.map(({ camera }) => camera), ...draft.cameras].map((camera) => [cameraKey(camera), camera]),
  )
  const cameraOptions = [...camerasByKey].map(([value, camera]) => ({
    value,
    label: cameraName(camera) ?? camera.model,
  }))
  const hasShared = libraries.some((library) => library.kind === 'shared')

  return (
    <>
      <Chips
        label={m.smart_people()}
        placeholder={m.smart_people_pick()}
        empty={m.person_none_found()}
        options={personOptions}
        known={anyPerson}
        chosen={draft.people}
        onChange={(people) => set({ people })}
      >
        {draft.people.length > 1 && (
          <PeopleMatchToggle match={draft.peopleMatch} onChange={(peopleMatch) => set({ peopleMatch })} />
        )}
      </Chips>
      <TimeFields time={draft.time} asked={asked} onChange={(time) => set({ time })} />
      <Chips
        label={m.smart_places()}
        placeholder={m.search_place_pick()}
        empty={m.search_place_empty()}
        options={toChoose}
        chosen={draft.places}
        onChange={(places) => set({ places })}
      />
      <div className="flex flex-wrap gap-x-8 gap-y-5">
        <Field className="w-auto">
          <FieldTitle>{m.smart_kind()}</FieldTitle>
          <div className="flex flex-wrap gap-2">
            <KindToggle kind={draft.kind} onChange={(kind) => set({ kind })} />
            <Toggle
              variant="outline"
              size="sm"
              pressed={draft.favourites}
              onPressedChange={(favourites) => set({ favourites })}
            >
              <HeartIcon data-icon="inline-start" />
              {m.search_favourites()}
            </Toggle>
          </div>
        </Field>
        {hasShared && (
          <Field className="w-auto max-w-full">
            <FieldTitle>{m.scope_label()}</FieldTitle>
            <div>
              <ScopeSwitch scope={draft.scope} onChange={(scope) => set({ scope })} />
            </div>
          </Field>
        )}
      </div>
      <Collapsible defaultOpen={more}>
        <CollapsibleTrigger render={<Button variant="ghost" size="sm" className="-ml-2.5" />}>
          <ChevronRightIcon data-icon="inline-start" className="transition-transform in-data-panel-open:rotate-90" />
          {m.smart_more()}
        </CollapsibleTrigger>
        <CollapsibleContent>
          <FieldGroup className="gap-5 pt-3">
            <Field>
              <FieldLabel htmlFor={collectionId}>{m.collection()}</FieldLabel>
              <CollectionSelect
                id={collectionId}
                className="w-full sm:w-52"
                collection={draft.collection}
                onChange={(collection) => set({ collection })}
              />
            </Field>
            <Field>
              <FieldTitle>{m.smart_rating()}</FieldTitle>
              <StarPicker label={m.smart_rating()} rating={draft.rating} onChange={(rating) => set({ rating })} />
            </Field>
            <Chips
              label={m.keywords()}
              placeholder={m.smart_keywords_pick()}
              empty={m.keywords_empty()}
              options={keywordOptions(keywords, draft.keywords)}
              chosen={draft.keywords}
              onChange={(keywords) => set({ keywords })}
            />
            <Chips
              label={m.smart_cameras()}
              placeholder={m.smart_cameras_pick()}
              empty={m.smart_cameras_empty()}
              options={cameraOptions}
              chosen={draft.cameras.map(cameraKey)}
              onChange={(keys) => set({ cameras: keys.flatMap((key) => camerasByKey.get(key) ?? []) })}
            />
            <Chips
              label={m.smart_contributors()}
              placeholder={m.smart_contributors_pick()}
              empty={m.shared_invite_search_empty()}
              options={users.map((user) => ({ value: user.id, label: user.name }))}
              chosen={draft.contributors}
              onChange={(contributors) => set({ contributors })}
            />
            <Chips
              label={m.smart_albums()}
              placeholder={m.smart_albums_pick()}
              empty={m.album_search_empty()}
              options={albums.filter(({ smart }) => !smart).map((album) => ({ value: album.id, label: album.name }))}
              chosen={draft.albums}
              onChange={(albums) => set({ albums })}
            />
            <Chips
              label={m.smart_without_people()}
              placeholder={m.smart_without_people_pick()}
              empty={m.person_none_found()}
              options={personOptions}
              known={anyPerson}
              chosen={draft.withoutPeople}
              onChange={(withoutPeople) => set({ withoutPeople })}
            />
            <Chips
              label={m.smart_without_places()}
              placeholder={m.smart_without_places_pick()}
              empty={m.search_place_empty()}
              options={toChoose}
              chosen={draft.withoutPlaces}
              onChange={(withoutPlaces) => set({ withoutPlaces })}
            />
            <FieldDescription>{m.smart_without_description()}</FieldDescription>
          </FieldGroup>
        </CollapsibleContent>
      </Collapsible>
    </>
  )
}

function Chips<Value extends string | number>({
  label,
  options,
  known = options,
  chosen,
  children,
  ...field
}: {
  label: string
  placeholder: string
  empty: string
  options: readonly ChipOption<Value>[]
  /** What `chosen` may name when that is more than there is to choose. */
  known?: readonly ChipOption<Value>[]
  chosen: readonly Value[]
  onChange: (values: Value[]) => void
  children?: ReactNode
}) {
  const id = useId()
  return (
    <Field>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <ChipsField
        id={id}
        options={options}
        chosen={chosen.map(
          (value) => known.find((option) => option.value === value) ?? { value, label: m.smart_unknown() },
        )}
        limit={MAX_ENTRIES}
        more={m.smart_add()}
        {...field}
      />
      {children}
    </Field>
  )
}

const MATCHES: { value: PeopleMatch; label: () => string }[] = [
  { value: 'all', label: m.smart_people_all },
  { value: 'any', label: m.smart_people_any },
]

function PeopleMatchToggle({ match, onChange }: { match: PeopleMatch; onChange: (match: PeopleMatch) => void }) {
  return (
    <ToggleGroup
      aria-label={m.smart_people_match()}
      variant="outline"
      size="sm"
      spacing={0}
      value={[match]}
      onValueChange={([next]: unknown[]) => {
        // Pressing the chosen one again would leave none chosen; it stays.
        const chosen = MATCHES.find(({ value }) => value === next)
        if (chosen) onChange(chosen.value)
      }}
    >
      {MATCHES.map(({ value, label }) => (
        <ToggleGroupItem key={value} value={value}>
          {label()}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}

const timeModes = (): { value: TimeMode; label: string }[] => [
  { value: 'any', label: m.smart_time_any() },
  { value: 'year', label: m.smart_time_year() },
  { value: 'dates', label: m.smart_time_dates() },
  { value: 'last', label: m.smart_time_last() },
]

const units = (): { value: TimeDraft['unit']; label: string }[] => [
  { value: 'days', label: m.smart_unit_days() },
  { value: 'months', label: m.smart_unit_months() },
]

const WHOLE: Intl.NumberFormatOptions = { maximumFractionDigits: 0 }

function TimeFields({
  time,
  asked,
  onChange,
}: {
  time: TimeDraft
  asked: boolean
  onChange: (time: TimeDraft) => void
}) {
  const id = useId()
  const error = asked ? timeError(time) : undefined
  const set = (changes: Partial<TimeDraft>) => onChange({ ...time, ...changes })
  return (
    <div className="grid items-start gap-3 sm:grid-cols-[13rem_1fr]">
      <LabelledSelect label={m.smart_time()} items={timeModes()} value={time.mode} onChange={(mode) => set({ mode })} />
      {time.mode === 'year' && (
        <NumberField
          label={m.date_year()}
          value={time.year}
          format={WHOLE}
          error={error}
          className="w-28"
          onValueChange={(year) => set({ year })}
        />
      )}
      {time.mode === 'dates' && (
        <div className="flex flex-col gap-2">
          <div className="grid grid-cols-2 gap-3">
            <Day
              label={m.smart_time_from()}
              clear={m.smart_time_from_clear()}
              day={time.from}
              describedBy={error && `${id}-error`}
              onChange={(from) => set({ from })}
            />
            <Day
              label={m.smart_time_to()}
              clear={m.smart_time_to_clear()}
              day={time.to}
              describedBy={error && `${id}-error`}
              onChange={(to) => set({ to })}
            />
          </div>
          {error !== undefined && <FieldError id={`${id}-error`}>{error}</FieldError>}
        </div>
      )}
      {time.mode === 'last' && (
        <div className="grid grid-cols-[7rem_10rem] items-start gap-3">
          <NumberField
            label={m.smart_time_count()}
            value={time.count}
            format={WHOLE}
            error={error}
            onValueChange={(count) => set({ count })}
          />
          <LabelledSelect
            label={m.smart_time_unit()}
            items={units()}
            value={time.unit}
            onChange={(unit) => set({ unit })}
          />
        </div>
      )}
    </div>
  )
}

function LabelledSelect<Value extends string>({
  label,
  items,
  value,
  onChange,
}: {
  label: string
  items: { value: Value; label: string }[]
  value: Value
  onChange: (value: Value) => void
}) {
  const id = useId()
  return (
    <Field>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <Select items={items} value={value} onValueChange={(next) => next !== null && onChange(next)}>
        <SelectTrigger id={id} className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {items.map(({ value, label }) => (
            <SelectItem key={value} value={value}>
              {label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </Field>
  )
}

function Day({
  label,
  clear,
  day,
  describedBy,
  onChange,
}: {
  label: string
  clear: string
  day: string | undefined
  describedBy: string | undefined
  onChange: (day: string | undefined) => void
}) {
  const id = useId()
  // The calendar offers years from lists when it has a first and a last one.
  const [latest] = useState(() => new Date(new Date().getFullYear() + 1, 11, 31))
  return (
    <Field data-invalid={describedBy !== undefined}>
      <FieldLabel id={`${id}-label`} htmlFor={id}>
        {label}
      </FieldLabel>
      <div className="flex items-center gap-1">
        <DatePicker
          id={id}
          labelId={`${id}-label`}
          day={day}
          earliest={new Date(FIRST_YEAR, 0, 1)}
          latest={latest}
          invalid={describedBy !== undefined}
          describedBy={describedBy}
          className="min-w-0 flex-1 justify-start font-normal"
          onChange={onChange}
        />
        {day !== undefined && (
          <IconButton size="icon-sm" label={clear} onClick={() => onChange(undefined)}>
            <XIcon />
          </IconButton>
        )}
      </div>
    </Field>
  )
}
