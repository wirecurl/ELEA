import type { ReactElement, ReactNode } from 'react'

import { ObjectContextMenu } from '@/components/entry-menus'
import { ContextMenuItem, ContextMenuSeparator } from '@/components/ui/context-menu'

import { AlbumMenuItems } from './album-menu-items'
import type { AlbumActions } from './use-album-actions'

/**
 * The context menu of an album wherever it is listed or open. `render` is the element that holds the album; the caller
 * renders the dialogs of `actions`.
 */
export function AlbumContextMenu({
  actions,
  opened,
  render,
  children,
}: {
  actions: AlbumActions
  /** Whether it is on the album's own page. */
  opened?: boolean
  render: ReactElement
  children: ReactNode
}) {
  return (
    <ObjectContextMenu
      render={render}
      menu={
        <AlbumMenuItems actions={actions} opened={opened} Item={ContextMenuItem} Separator={ContextMenuSeparator} />
      }
    >
      {children}
    </ObjectContextMenu>
  )
}
