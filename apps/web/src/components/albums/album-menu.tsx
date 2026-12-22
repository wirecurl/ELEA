import { EllipsisIcon, PencilIcon, Trash2Icon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { m } from '@/paraglide/messages'

import type { AlbumActions } from './use-album-actions'

/** A button with a menu to rename or delete an album; the caller renders the dialogs of `actions`. */
export function AlbumMenu({ actions, className }: { actions: AlbumActions; className?: string }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon" aria-label={m.album_actions()} className={className} />}
      >
        <EllipsisIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onClick={actions.rename}>
          <PencilIcon />
          {m.album_rename()}
        </DropdownMenuItem>
        <DropdownMenuItem variant="destructive" onClick={actions.askDelete}>
          <Trash2Icon />
          {m.album_delete()}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
