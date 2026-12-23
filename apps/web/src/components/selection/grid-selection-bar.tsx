import { CalendarClockIcon, MapPinIcon, RotateCcwSquareIcon, RotateCwSquareIcon } from 'lucide-react'
import { type ReactNode, useCallback, useRef } from 'react'

import type { TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import { ActionButton } from './action-button'
import { type ActionAsset, AssetActions, type AssetActionsHandle } from './asset-actions'
import { DownloadAction } from './download-action'
import { SelectionBar } from './selection-bar'

/**
 * The selection bar of a grid, with the shortcuts F to favourite, E to edit one photo, R and Shift+R to turn, C and V to
 * copy and paste light and colour, T for the capture time, L for the location and Delete to trash, and a download of all.
 */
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
    else if (event.key === 'e') actions.current?.edit()
    else if (event.key === 'r') actions.current?.turn(1)
    else if (event.key === 'R') actions.current?.turn(3)
    else if (event.key === 'c') actions.current?.copyColour()
    else if (event.key === 'v') actions.current?.pasteColour()
    else if (event.key === 'l') actions.current?.askLocation()
    else if (event.key === 'Delete') actions.current?.askTrash()
    else return
    event.preventDefault()
  }, [])
  const turnBlocked = assets.some(({ kind }) => kind === 'image') ? undefined : m.turn_only_photos()
  return (
    <SelectionBar count={assets.length} onClear={onClear} onKey={onKey}>
      {children}
      <DownloadAction assetIds={assets.map((asset) => asset.id)} />
      <ActionButton
        label={m.action_turn_left()}
        shortcut="Shift+R"
        icon={RotateCcwSquareIcon}
        blocked={turnBlocked}
        onClick={() => actions.current?.turn(3)}
      />
      <ActionButton
        label={m.action_turn_right()}
        shortcut="R"
        icon={RotateCwSquareIcon}
        blocked={turnBlocked}
        onClick={() => actions.current?.turn(1)}
      />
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
