import type { AssetKind, Collection, SearchQuery, TimelineScope } from '@/lib/api/schema.gen'
import { collectionOf } from '@/lib/collections'
import type { TimelineOf } from '@/lib/timeline/views'

/** A search as the address carries it: the text and the filters that narrow it. */
export interface SearchOf {
  q?: string
  /** Absent for both libraries. */
  scope?: Exclude<TimelineScope, 'all'>
  kind?: AssetKind
  favourites?: true
  archived?: true
  place?: number
  collection?: Collection
  /** The people every asset found shows. */
  people?: string[]
  /** The first day, `YYYY-MM-DD`. */
  from?: string
  /** The last day, `YYYY-MM-DD`. */
  to?: string
}

const DAY = /^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$/
const MAX_PLACE_ID = 2 ** 32 - 1

/** The most people the server takes. */
const MAX_PEOPLE = 10
const UUID = /^[\da-f]{8}(-[\da-f]{4}){3}-[\da-f]{12}$/

function peopleOf(value: unknown): string[] | undefined {
  if (!Array.isArray(value)) return undefined
  const ids = value.filter((id): id is string => typeof id === 'string' && UUID.test(id))
  return ids.length === 0 ? undefined : [...new Set(ids)].slice(0, MAX_PEOPLE)
}

const day = (value: unknown) => (typeof value === 'string' && DAY.test(value) ? value : undefined)

/** Keeps what an address may carry and drops the rest, so a hand-edited address never sends a bad request. */
export function validateSearchOf(search: Record<string, unknown>): SearchOf {
  const q = typeof search.q === 'string' ? search.q : typeof search.q === 'number' ? String(search.q) : undefined
  const place = search.place
  // Every key is set, if only to undefined, as the router keeps the address's own values under those left out.
  return {
    q: q?.trim() ? q : undefined,
    scope: search.scope === 'personal' || search.scope === 'shared' ? search.scope : undefined,
    kind: search.kind === 'image' || search.kind === 'video' ? search.kind : undefined,
    favourites: search.favourites === true ? true : undefined,
    archived: search.archived === true ? true : undefined,
    place:
      typeof place === 'number' && Number.isInteger(place) && place >= 0 && place <= MAX_PLACE_ID ? place : undefined,
    collection: collectionOf(search.collection),
    people: peopleOf(search.people),
    from: day(search.from),
    to: day(search.to),
  }
}

/** The body of `POST /api/search` for one page. */
export const searchBody = (search: SearchOf, offset: number, limit: number): SearchQuery => ({
  text: search.q?.trim() ?? '',
  scope: search.scope ?? 'all',
  kind: search.kind,
  favourites: search.favourites ?? false,
  archived: search.archived ?? false,
  place: search.place,
  collection: search.collection,
  people: search.people,
  from: search.from,
  to: search.to,
  offset,
  limit,
})

/** The timeline whose stacks the results of a search stand for. It takes one person; the others only narrow it more. */
export const timelineOfSearch = (search: SearchOf): TimelineOf => ({
  view: search.archived ? 'archive' : search.favourites ? 'favourites' : 'library',
  scope: search.scope ?? 'all',
  place: search.place,
  collection: search.collection,
  person: search.people?.[0],
})
