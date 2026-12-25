import type { Asset, TimelineAsset } from '@/lib/api/schema.gen'

import type { MonthPart } from './parts'
import { placedBy, type TimelineOf } from './views'

/**
 * The month the timeline places an asset in: by its local capture date, else by when it arrived, or always by that.
 * Only the server knows it where the timeline goes by when the user edited the asset.
 */
export function monthOf({ capture, createdAt }: Pick<Asset, 'capture' | 'createdAt'>, of: TimelineOf) {
  const by = placedBy(of)
  if (by === 'edited') return undefined
  return (by === 'added' ? createdAt : (capture?.local ?? createdAt)).slice(0, 7)
}

export interface Neighbours {
  /** The asset as the timeline lists it; absent when the timeline does not show it. */
  current?: TimelineAsset
  /** The part before and after in the timeline's order, newest first. */
  newer?: MonthPart
  older?: MonthPart
  /** The asset before and after in the timeline's order; absent at the ends and while a part loads. */
  previous?: TimelineAsset
  next?: TimelineAsset
}

/** Where `id` sits in `part` of the timeline's `parts`, with the assets beside it, across parts and months. */
export function neighbours(
  parts: readonly MonthPart[],
  assetsOf: (part: MonthPart) => readonly TimelineAsset[] | undefined,
  part: MonthPart,
  id: string,
): Neighbours {
  const at = parts.findIndex(({ key }) => key === part.key)
  const newer = parts[at - 1]
  const older = at < 0 ? undefined : parts[at + 1]
  const assets = assetsOf(part) ?? []
  const index = assets.findIndex((asset) => asset.id === id)
  if (index < 0) return {}
  return {
    current: assets[index],
    newer,
    older,
    previous: assets[index - 1] ?? (newer && assetsOf(newer)?.at(-1)),
    next: assets[index + 1] ?? (older && assetsOf(older)?.[0]),
  }
}
