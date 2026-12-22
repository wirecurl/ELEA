import { linkOptions } from '@tanstack/react-router'

import { searchOf, VIEW_ROUTES } from '@/lib/timeline/views'

import type { TileOpen } from './tile'

/** Where a tile leads: the viewer over its grid, which stays in place under it. */
export function tileLink(open: TileOpen, assetId: string) {
  const state = { fromTimeline: true }
  if ('albumId' in open) {
    return linkOptions({ to: '/albums/$albumId/$assetId', params: { albumId: open.albumId, assetId }, state })
  }
  if ('linkToken' in open) {
    return linkOptions({ to: '/s/$token/$assetId', params: { token: open.linkToken, assetId }, state })
  }
  if ('search' in open) {
    return linkOptions({ to: '/search/$assetId', params: { assetId }, search: open.search, state })
  }
  const { place, view, scope } = open.timeline
  if (place !== undefined) {
    return linkOptions({
      to: '/places/$placeId/$assetId',
      params: { placeId: String(place), assetId },
      search: searchOf(scope),
      state,
    })
  }
  return linkOptions({ to: VIEW_ROUTES[view].asset, params: { assetId }, search: searchOf(scope), state })
}
