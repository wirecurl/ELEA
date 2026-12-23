import type { ReactElement, ReactNode } from 'react'

import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from '@/components/ui/context-menu'
import { isMenuKey, openContextMenu } from '@/lib/context-menu'

import { AlbumMenuItems } from './album-menu-items'
import type { AlbumActions } from './use-album-actions'

/**
 * The context menu of an album wherever it is listed. `render` is the element that holds the album; the caller renders
 * the dialogs of `actions`.
 */
export function AlbumContextMenu({
  actions,
  render,
  children,
}: {
  actions: AlbumActions
  render: ReactElement
  children: ReactNode
}) {
  return (
    <ContextMenu>
      <ContextMenuTrigger
        render={render}
        onKeyDown={(event) => {
          if (!isMenuKey(event) || !(event.target instanceof Element)) return
          event.preventDefault()
          openContextMenu(event.target)
        }}
      >
        {children}
      </ContextMenuTrigger>
      <ContextMenuContent>
        <AlbumMenuItems actions={actions} Item={ContextMenuItem} Separator={ContextMenuSeparator} />
      </ContextMenuContent>
    </ContextMenu>
  )
}
