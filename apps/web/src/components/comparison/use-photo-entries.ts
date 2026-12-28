import { HeartIcon, HeartOffIcon, StarIcon, XIcon } from 'lucide-react'

import { useStarKeys } from '@/components/labels/use-star-keys'
import { ASSET_KEYS } from '@/components/selection/asset-keys'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import type { ActionEntry, EntryGroups } from '@/lib/entries'
import { m } from '@/paraglide/messages'

import type { ComparedPhoto } from './use-compared-photos'

export const COMPARISON_KEYS = { takeOut: 'X', bringBack: 'Shift+X' }

/** What can be done with a photo of the comparison, as the entries of its menu and as keys. */
export function usePhotoEntries(
  photo: ComparedPhoto | undefined,
  takeOut: { blocked?: string; run: () => void },
): { out: ActionEntry; groups: EntryGroups; keys: EntryGroups } {
  const command = useBatchedCommand()
  const asset = photo?.asset
  const stars = useStarKeys(asset ? [asset.id] : [])
  const favourite = asset?.favourite ?? false
  const rating = asset?.rating ?? null

  const out: ActionEntry = {
    key: 'take-out',
    label: m.compare_take_out(),
    icon: XIcon,
    shortcut: COMPARISON_KEYS.takeOut,
    ...takeOut,
  }
  const like: ActionEntry = {
    key: 'favourite',
    label: favourite ? m.action_unfavourite() : m.action_favourite(),
    icon: favourite ? HeartOffIcon : HeartIcon,
    shortcut: ASSET_KEYS.favourite,
    blocked: photo && !asset ? m.favourites_not_own() : undefined,
    run: () => {
      if (asset)
        void command.send([asset.id], (assetIds) => ({ type: 'setFavourite', assetIds, favourite: !favourite }))
    },
  }
  const blockedStars = photo && !asset ? m.stars_not_own() : undefined
  return {
    out,
    groups: [
      asset
        ? [
            like,
            {
              key: 'stars',
              label: m.rating(),
              icon: StarIcon,
              groups: [
                stars.map(({ key, run }, count) => ({
                  key,
                  label: count === 0 ? m.rating_none() : m.rating_stars({ count }),
                  chosen: count === (rating ?? 0),
                  choose: run,
                })),
              ],
            },
          ]
        : [],
      [out],
    ],
    keys: [[like, ...stars.map((entry) => ({ ...entry, blocked: blockedStars })), out]],
  }
}
