import { linkOptions } from '@tanstack/react-router'

import { searchOf, VIEW_ROUTES } from '@/lib/timeline/views'

import type { TileOpen } from './tile'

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
  const { place, view, scope } = open.timeline
  if (place !== undefined) {
    return linkOptions({
      to: '/places/$placeId/$assetId',
      params: { placeId: String(place), assetId },
      search: searchOf(scope),
      ...opened,
    })
  }
  return linkOptions({ to: VIEW_ROUTES[view].asset, params: { assetId }, search: searchOf(scope), ...opened })
}
