import type { MonthPlaces, TimelineBucket } from '@/lib/api/schema.gen'
import { formatCount, formatList, formatMonth, formatWallClock, inLocale } from '@/lib/format'
import type { GridAsset } from '@/lib/timeline/layout'
import { placedBy, type TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** What a tile is called for assistive technology, such as "Photo, 31 May 2024 at 23:30, favourite". */
export function assetLabel(
  asset: Pick<GridAsset, 'kind' | 'livePhoto' | 'capture' | 'favourite' | 'stack'>,
  selected = false,
  note?: string,
  shared = false,
): string {
  return [
    asset.kind === 'video' ? m.tile_video() : asset.livePhoto ? m.tile_live_photo() : m.tile_photo(),
    asset.capture && formatWallClock(asset.capture.local),
    asset.favourite && m.tile_favourite(),
    shared && m.tile_shared(),
    asset.stack &&
      asset.stack.size > 1 &&
      m.tile_stack({ count: asset.stack.size, shown: formatCount(asset.stack.size) }),
    note,
    selected && m.tile_selected(),
  ]
    .filter(Boolean)
    .join(', ')
}

/** The heading of a month, which says so when it is the month its photos were added or edited in. */
export function monthTitle(month: string, of: TimelineOf): string {
  const name = formatMonth(month)
  return { captured: name, added: m.timeline_added({ month: name }), edited: m.timeline_edited({ month: name }) }[
    placedBy(of)
  ]
}

/** What a month holds, such as "Lisbon, Porto and 2 more places · 312 items". */
export function monthDetail(bucket: TimelineBucket, withPlaces = true): string {
  const { count } = bucket
  const { places, morePlaces } = inLocale<MonthPlaces>(bucket)
  const where = [
    ...places,
    ...(morePlaces > 0 ? [m.timeline_more_places({ count: morePlaces, shown: formatCount(morePlaces) })] : []),
  ]
  return [withPlaces && where.length > 0 && formatList(where), m.timeline_count({ count, shown: formatCount(count) })]
    .filter(Boolean)
    .join(' · ')
}
