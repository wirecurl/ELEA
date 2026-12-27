import { linkOptions } from '@tanstack/react-router'

import { searchOf, type TimelineOf, VIEW_ROUTES } from '@/lib/timeline/views'

import type { TileOpen } from './tile'

/** The page of a timeline. */
export function timelineLink({ view, scope, place, person, collection, trip }: TimelineOf) {
  if (person !== undefined) return linkOptions({ to: '/people/$personId', params: { personId: person } })
  const search = searchOf(scope)
  if (place !== undefined) return linkOptions({ to: '/places/$placeId', params: { placeId: String(place) }, search })
  if (collection !== undefined) {
    return linkOptions({ to: '/collections/$collectionId', params: { collectionId: collection }, search })
  }
  if (trip !== undefined) return linkOptions({ to: '/collections/trips/$tripId', params: { tripId: trip }, search })
  return linkOptions({ to: VIEW_ROUTES[view].list, search })
}

/** The viewer over a timeline. */
export function timelineAssetLink({ view, scope, place, person, collection, trip }: TimelineOf, assetId: string) {
  if (person !== undefined) {
    return linkOptions({ to: '/people/$personId/$assetId', params: { personId: person, assetId } })
  }
  const search = searchOf(scope)
  if (place !== undefined) {
    return linkOptions({ to: '/places/$placeId/$assetId', params: { placeId: String(place), assetId }, search })
  }
  if (collection !== undefined) {
    const params = { collectionId: collection, assetId }
    return linkOptions({ to: '/collections/$collectionId/$assetId', params, search })
  }
  if (trip !== undefined) {
    return linkOptions({ to: '/collections/trips/$tripId/$assetId', params: { tripId: trip, assetId }, search })
  }
  return linkOptions({ to: VIEW_ROUTES[view].asset, params: { assetId }, search })
}

/** Where a tile leads: the viewer over its grid, which stays in place under it. */
export function tileLink(open: TileOpen, assetId: string) {
  // The page stays where it is under the viewer, or closing it would not lead back to the same spot.
  const opened = { state: { fromTimeline: true }, resetScroll: false }
  if ('albumId' in open) {
    return linkOptions({ to: '/albums/$albumId/$assetId', params: { albumId: open.albumId, assetId }, ...opened })
  }
  if ('linkToken' in open) {
    return linkOptions({ to: '/s/$token/$assetId', params: { token: open.linkToken, assetId }, ...opened })
  }
  if ('search' in open) {
    return linkOptions({ to: '/search/$assetId', params: { assetId }, search: open.search, ...opened })
  }
  if ('memory' in open) {
    const { date, year, scope } = open.memory
    return linkOptions({
      to: '/memories/$date/$year/$assetId',
      params: { date, year: String(year), assetId },
      search: searchOf(scope),
      ...opened,
    })
  }
  if ('guests' in open) {
    return linkOptions({
      to: '/guest-photos/$fileId',
      params: { fileId: assetId },
      search: open.guests === 'refused' ? { show: open.guests } : {},
      ...opened,
    })
  }
  if ('hidden' in open) return linkOptions({ to: '/hidden', state: { hiddenAsset: assetId }, resetScroll: false })
  return linkOptions({ ...timelineAssetLink(open.timeline, assetId), ...opened })
}
