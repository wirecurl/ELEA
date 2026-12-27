import type { Collection, TimelineOrder, TimelineScope, TimelineView } from '@/lib/api/schema.gen'

/** What a timeline shows: one of its views, of both libraries or one, of every place or one, of
 *  everybody or one person, everything, a collection or a trip. */
export interface TimelineOf {
  view: TimelineView
  scope: TimelineScope
  /** Only the assets taken at the place with this id. */
  place?: number
  /** Only the assets that show the person with this id. */
  person?: string
  /** Only the assets of this collection. */
  collection?: Collection
  /** Only the assets of the trip with this id. */
  trip?: string
  /** What its months go by; absent for the capture time and in a collection that goes by its own. */
  order?: Exclude<TimelineOrder, 'captured'>
}

/** The timeline of all photos. */
export const libraryTimeline = (scope: TimelineScope = 'all', order: TimelineOrder = 'captured'): TimelineOf => ({
  view: 'library',
  scope,
  order: order === 'captured' ? undefined : order,
})

/** Whether a timeline shows all photos of its libraries. */
export const showsEverything = ({ view, place, person, collection, trip }: TimelineOf) =>
  view === 'library' && [place, person, collection, trip].every((only) => only === undefined)

/** What the months of a timeline go by. */
export function placedBy({ collection, order }: TimelineOf): TimelineOrder | 'edited' {
  if (collection === 'recentlyAdded') return 'added'
  if (collection === 'recentlyEdited') return 'edited'
  return order ?? 'captured'
}

/** The page of each timeline view, and the viewer over it. */
export const VIEW_ROUTES = {
  library: { list: '/', asset: '/photos/$assetId' },
  favourites: { list: '/favourites', asset: '/favourites/$assetId' },
  archive: { list: '/archive', asset: '/archive/$assetId' },
} as const satisfies Record<TimelineView, { list: string; asset: string }>

export interface PhotosSearch {
  /** An address without one shows both libraries, a link without one those chosen last. */
  scope?: TimelineScope
}

const SCOPES: readonly unknown[] = ['all', 'personal', 'shared'] satisfies TimelineScope[]
const isScope = (value: unknown): value is TimelineScope => SCOPES.includes(value)

// Names the scope in any case: the router keeps what a validator leaves out.
export const validatePhotosSearch = ({ scope }: Record<string, unknown>): PhotosSearch => ({
  scope: isScope(scope) ? scope : undefined,
})

export const searchOf = (scope: TimelineScope): PhotosSearch => ({ scope })

const MAX_PLACE_ID = 2 ** 32 - 1

/** A place id from an address, which takes the server's ids only: decimal, without sign or leading zero. */
export function placeIdOf(text: string): number | undefined {
  if (!/^(0|[1-9]\d{0,9})$/.test(text)) return undefined
  const id = Number(text)
  return id <= MAX_PLACE_ID ? id : undefined
}
