import { type ReactNode, useCallback, useRef } from 'react'

import type { TimelineScope, TimelineView } from '@/lib/api/schema.gen'

import { type ActionAsset, AssetActions, type AssetActionsHandle } from './asset-actions'
import { DownloadAction } from './download-action'
import { SelectionBar } from './selection-bar'

/** The selection bar of a grid, with the shortcuts F to favourite and Delete to trash, and a download of all. */
export function GridSelectionBar({
  assets,
  stacks,
  onClear,
  children,
}: {
  assets: readonly ActionAsset[]
  /** The timeline view whose stacks the assets stand for. */
  stacks?: { view: TimelineView; scope: TimelineScope }
  onClear: () => void
  children?: ReactNode
}) {
  const actions = useRef<AssetActionsHandle>(null)
  const onKey = useCallback((event: KeyboardEvent) => {
    if (event.key === 'f') actions.current?.toggleFavourite()
    else if (event.key === 'Delete') actions.current?.askTrash()
    else return
    event.preventDefault()
  }, [])
  return (
    <SelectionBar count={assets.length} onClear={onClear} onKey={onKey}>
      {children}
      <DownloadAction assetIds={assets.map((asset) => asset.id)} />
      <AssetActions ref={actions} assets={assets} stacks={stacks} onDone={onClear} />
    </SelectionBar>
  )
}
