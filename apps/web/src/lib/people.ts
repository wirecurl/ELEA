import type { PersonSummary } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

/** What to call a person, also one nobody named yet. */
export const personName = (person: { name?: string | null }): string => person.name ?? m.person_unnamed()

/** Whether two names are the same to a reader, whatever their case and accents. */
export const isSameName = (one: string, other: string): boolean =>
  one.trim().localeCompare(other.trim(), getLocale(), { sensitivity: 'base' }) === 0

/** The people of a library with a name, by name, but for one. */
export const namedIn = (people: readonly PersonSummary[], libraryId: string, except?: string): PersonSummary[] =>
  people
    .filter((person) => person.name != null && person.libraryId === libraryId && person.id !== except)
    .sort((one, other) => personName(one).localeCompare(personName(other), getLocale()))

export interface PeopleGroups {
  named: PersonSummary[]
  unnamed: PersonSummary[]
  hidden: PersonSummary[]
}

/** The people as their page lists them, each group in the order the server gives. */
export const groupPeople = (people: readonly PersonSummary[]): PeopleGroups => ({
  named: people.filter((person) => !person.hidden && person.name != null),
  unnamed: people.filter((person) => !person.hidden && person.name == null),
  hidden: people.filter((person) => person.hidden),
})

/** How many photos show the person, in words. */
export const photoCount = (person: PersonSummary): string =>
  m.person_photos({ count: person.photoCount, shown: formatCount(person.photoCount) })
