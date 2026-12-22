import type { AssetKind, SearchQuery, TimelineScope } from '@/lib/api/schema.gen'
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
  /** The first day, `YYYY-MM-DD`. */
  from?: string
  /** The last day, `YYYY-MM-DD`. */
  to?: string
}

const DAY = /^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$/
const MAX_PLACE_ID = 2 ** 32 - 1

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
  from: search.from,
  to: search.to,
  offset,
  limit,
})

/** The timeline view whose stacks the results of a search stand for. */
export const timelineOfSearch = (search: SearchOf): TimelineOf => ({
  view: search.archived ? 'archive' : search.favourites ? 'favourites' : 'library',
  scope: search.scope ?? 'all',
  place: search.place,
})
