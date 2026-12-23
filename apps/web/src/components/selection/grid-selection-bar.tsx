import { CalendarClockIcon, MapPinIcon } from 'lucide-react'
import { type ReactNode, useCallback, useRef } from 'react'

import type { TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import { ActionButton } from './action-button'
import { type ActionAsset, AssetActions, type AssetActionsHandle } from './asset-actions'
import { DownloadAction } from './download-action'
import { SelectionBar } from './selection-bar'

/** The selection bar of a grid, with the shortcuts F to favourite, T for the capture time, L for the location and Delete to trash, and a download of all. */
export function GridSelectionBar({
  assets,
  stacks,
  onClear,
  children,
}: {
  assets: readonly ActionAsset[]
  /** The timeline whose stacks the assets stand for. */
  stacks?: TimelineOf
  onClear: () => void
  children?: ReactNode
}) {
  const actions = useRef<AssetActionsHandle>(null)
  const onKey = useCallback((event: KeyboardEvent) => {
    if (event.key === 'f') actions.current?.toggleFavourite()
    else if (event.key === 't') actions.current?.askCaptureTime()
    else if (event.key === 'l') actions.current?.askLocation()
    else if (event.key === 'Delete') actions.current?.askTrash()
    else return
    event.preventDefault()
  }, [])
  return (
    <SelectionBar count={assets.length} onClear={onClear} onKey={onKey}>
      {children}
      <DownloadAction assetIds={assets.map((asset) => asset.id)} />
      <ActionButton
        label={m.action_correct_time()}
        shortcut="T"
        icon={CalendarClockIcon}
        onClick={() => actions.current?.askCaptureTime()}
      />
      <ActionButton
        label={m.action_correct_location()}
        shortcut="L"
        icon={MapPinIcon}
        onClick={() => actions.current?.askLocation()}
      />
      <AssetActions ref={actions} assets={assets} stacks={stacks} onDone={onClear} />
    </SelectionBar>
  )
}
