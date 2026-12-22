import { useNavigate } from '@tanstack/react-router'
import { Link2Icon, MaximizeIcon, PencilIcon, Trash2Icon } from 'lucide-react'
import type { ReactElement, ReactNode } from 'react'

import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from '@/components/ui/context-menu'
import type { Album } from '@/lib/api/schema.gen'
import { isMenuKey, openContextMenu } from '@/lib/context-menu'
import { m } from '@/paraglide/messages'

import type { AlbumActions } from './use-album-actions'

/**
 * The context menu of an album wherever it is listed: open, rename, share and delete. `render` is the element that
 * holds the album; the caller renders the dialogs of `actions`.
 */
export function AlbumContextMenu({
  album,
  actions,
  render,
  children,
}: {
  album: Album
  actions: AlbumActions
  render: ReactElement
  children: ReactNode
}) {
  const navigate = useNavigate()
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
        <ContextMenuItem onClick={() => void navigate({ to: '/albums/$albumId', params: { albumId: album.id } })}>
          <MaximizeIcon />
          {m.menu_open()}
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem onClick={actions.rename}>
          <PencilIcon />
          {m.menu_album_rename()}
        </ContextMenuItem>
        <ContextMenuItem onClick={actions.share}>
          <Link2Icon />
          {m.menu_album_share()}
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem variant="destructive" onClick={actions.askDelete}>
          <Trash2Icon />
          {m.menu_album_delete()}
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  )
}
