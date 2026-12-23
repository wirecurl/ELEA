import type { Asset, TimelineAsset, TimelineBucket } from '@/lib/api/schema.gen'

import type { TimelineOf } from './views'

/** The month the timeline places an asset in: by its local capture date, else by when it arrived, or always by that. */
export const monthOf = ({ capture, createdAt }: Pick<Asset, 'capture' | 'createdAt'>, order?: TimelineOf['order']) =>
  (order === 'added' ? createdAt : (capture?.local ?? createdAt)).slice(0, 7)

export interface Neighbours {
  /** The asset as the timeline lists it; absent when the timeline does not show it. */
  current?: TimelineAsset
  /** The month before and after in the timeline's order, newest first. */
  newerMonth?: string
  olderMonth?: string
  /** The asset before and after in the timeline's order; absent at the ends and while a month loads. */
  previous?: TimelineAsset
  next?: TimelineAsset
}

/** Where `id` sits in `month` of the timeline, with the assets beside it, across month boundaries. */
export function neighbours(
  buckets: readonly TimelineBucket[],
  assetsOf: (month: string) => readonly TimelineAsset[] | undefined,
  month: string,
  id: string,
): Neighbours {
  const bucket = buckets.findIndex((entry) => entry.month === month)
  const newerMonth = buckets[bucket - 1]?.month
  const olderMonth = bucket < 0 ? undefined : buckets[bucket + 1]?.month
  const assets = assetsOf(month) ?? []
  const index = assets.findIndex((asset) => asset.id === id)
  if (index < 0) return {}
  return {
    current: assets[index],
    newerMonth,
    olderMonth,
    previous: assets[index - 1] ?? (newerMonth === undefined ? undefined : assetsOf(newerMonth)?.at(-1)),
    next: assets[index + 1] ?? (olderMonth === undefined ? undefined : assetsOf(olderMonth)?.[0]),
  }
}
