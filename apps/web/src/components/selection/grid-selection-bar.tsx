import { useState } from 'react'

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
  /** What only this grid offers, such as removing from an album. */
  here?: readonly ActionEntry[]
}) {
  const [menuOpen, setMenuOpen] = useState(false)
  const slideshow = useSlideshow(place)
  const ids = assets.map((asset) => asset.id)
  const { entries, groups, keys, dialogs } = useAssetEntries({
    assets,
    stacks,
    asksEdit: menuOpen,
    onDone: onClear,
    slideshow: () => slideshow.start(ids.length > 1 ? { only: ids } : { from: ids[0] }),
    here,
  })
  return (
    <SelectionBar
      count={assets.length}
      onClear={onClear}
      onKey={(event) => {
        if (runShortcut(keys, event)) event.preventDefault()
      }}
    >
      {[entries.favourite, entries.album, ...here, entries.archived, entries.zip, entries.trash].map((entry) => (
        <EntryButton key={entry.key} entry={entry} />
      ))}
      <MoreButton groups={groups} onOpenChange={setMenuOpen} />
      {dialogs}
      {slideshow.dialog}
    </SelectionBar>
  )
}
