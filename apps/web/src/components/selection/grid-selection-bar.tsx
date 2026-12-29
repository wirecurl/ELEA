import { useState } from 'react'

import { useComparison } from '@/components/comparison/use-comparison'
import { useStarKeys } from '@/components/labels/use-star-keys'
import type { SlideshowOf } from '@/components/slideshow/slides'
import { useSlideshow } from '@/components/slideshow/use-slideshow'
import { type ActionEntry, runShortcut } from '@/lib/entries'
import type { TimelineOf } from '@/lib/timeline/views'

import type { ActionAsset } from './action-asset'
import { EntryButton, MoreButton } from './entry-buttons'
import { SelectionBar } from './selection-bar'
import { useAssetEntries } from './use-asset-entries'

/**
 * The selection bar of a grid: what is done often with many photos as buttons, everything behind the last one, and
 * the keys of all of it.
 */
export function GridSelectionBar({
  assets,
  stacks,
  place,
  onClear,
  here = [],
}: {
  assets: readonly ActionAsset[]
  /** The timeline whose stacks the assets stand for. */
  stacks?: TimelineOf
  /** Where the grid's tiles open, whose photos and videos a slideshow goes through. */
  place: SlideshowOf
  onClear: () => void
  /** What only this grid offers, such as removing from an album; it takes the place of the favourites in the bar. */
  here?: readonly ActionEntry[]
}) {
  const [menuOpen, setMenuOpen] = useState(false)
  const slideshow = useSlideshow(place)
  const ids = assets.map((asset) => asset.id)
  const stars = useStarKeys(ids)
  const comparison = useComparison(assets, { stacks })
  const { entries, groups, keys, dialogs } = useAssetEntries({
    assets,
    stacks,
    asksEdit: menuOpen,
    onDone: onClear,
    slideshow: () => slideshow.start(ids.length > 1 ? { only: ids } : { from: ids[0] }),
    here,
    look: comparison.look,
  })
  return (
    <SelectionBar
      count={assets.length}
      onClear={onClear}
      onKey={(event) => {
        if (runShortcut([...keys, stars, [comparison.entry]], event)) event.preventDefault()
      }}
    >
      {[...(here.length > 0 ? here : [entries.favourite]), entries.album, entries.trash].map((entry) => (
        <EntryButton key={entry.key} entry={entry} />
      ))}
      <MoreButton groups={groups} onOpenChange={setMenuOpen} />
      {dialogs}
      {slideshow.dialog}
    </SelectionBar>
  )
}
