import { useMenuKeys } from '@/components/grid/menu-keys'
import type { MenuTarget } from '@/components/grid/tile-context-menu'
import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { ContextMenuContent, ContextMenuGroup, ContextMenuLabel } from '@/components/ui/context-menu'
import { type ActionEntry, runShortcut } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import type { TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import type { ActionAsset } from './action-asset'
import { useAssetEntries } from './use-asset-entries'

/**
 * The context menu of library tiles, with the same actions and confirmations as the viewer and the selection bar. An
 * action that takes the assets away clears a selection it acted on.
 */
export function AssetMenu({
  target,
  assets,
  stacks,
  onOpen,
  onClear,
  here,
}: {
  target: MenuTarget
  /** The assets of the target. */
  assets: readonly ActionAsset[]
  /** The timeline whose stacks the assets stand for. */
  stacks?: TimelineOf
  onOpen: () => void
  onClear: () => void
  /** What only this grid offers, such as removing from an album. */
  here?: readonly ActionEntry[]
}) {
  const { groups, keys, dialogs } = useAssetEntries({
    assets,
    stacks,
    asksEdit: true,
    onDone: () => {
      if (target.selection) onClear()
    },
    open: onOpen,
    here,
  })
  useMenuKeys((event) => runShortcut(keys, event))

  return (
    <>
      <ContextMenuContent className={MENU_WIDTH}>
        {target.selection && assets.length > 1 && (
          <ContextMenuGroup>
            <ContextMenuLabel>{m.selection_count({ shown: formatCount(assets.length) })}</ContextMenuLabel>
          </ContextMenuGroup>
        )}
        <MenuEntries kind="context" groups={groups} />
      </ContextMenuContent>
      {dialogs}
    </>
  )
}
