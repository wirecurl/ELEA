import { type ChipOption, ChipsField } from '@/components/chips-field'
import type { PersonSummary } from '@/lib/api/schema.gen'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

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
  const byId = new Map(people.map((person) => [person.id, person]))
  const optionOf = (id: string): ChipOption<string> => {
    const person = byId.get(id)
    return {
      value: id,
      label: personName(person ?? {}),
      faceId: person?.coverFaceId ?? null,
      shared: sharedLibraryId !== undefined && person?.libraryId === sharedLibraryId,
    }
  }
  const libraryId = chosen.map((id) => byId.get(id)?.libraryId).find((id) => id !== undefined)
  const options = people
    .filter((person) => person.name != null && !person.hidden)
    .filter((person) => libraryId === undefined || person.libraryId === libraryId)
    .map((person) => optionOf(person.id))
  if (options.length === 0 && chosen.length === 0) return null

  return (
    <ChipsField
      label={m.search_people()}
      options={options}
      chosen={chosen.map(optionOf)}
      onChange={onChange}
      placeholder={m.search_people_pick()}
      more={m.search_people_more()}
      empty={m.person_none_found()}
      className="flex-nowrap md:max-w-full md:flex-wrap"
      inputClassName="w-28 flex-none"
    />
  )
}
