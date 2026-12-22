import type { TimelineScope, TimelineView } from '@/lib/api/schema.gen'

/** The page of each timeline view, and the viewer over it. */
export const VIEW_ROUTES = {
  library: { list: '/', asset: '/photos/$assetId' },
  favourites: { list: '/favourites', asset: '/favourites/$assetId' },
  archive: { list: '/archive', asset: '/archive/$assetId' },
} as const satisfies Record<TimelineView, { list: string; asset: string }>

export interface PhotosSearch {
  /** Absent for both libraries. */
  scope?: Exclude<TimelineScope, 'all'>
}

export const validatePhotosSearch = (search: Record<string, unknown>): PhotosSearch =>
  search.scope === 'personal' || search.scope === 'shared' ? { scope: search.scope } : {}

export const searchOf = (scope: TimelineScope): PhotosSearch => (scope === 'all' ? {} : { scope })
