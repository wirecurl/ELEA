import { EllipsisIcon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { m } from '@/paraglide/messages'

import { AlbumMenuItems } from './album-menu-items'
import type { AlbumActions } from './use-album-actions'

/** A button with the menu of an album; the caller renders the dialogs of `actions`. */
export function AlbumMenu({
  actions,
  opened,
  className,
}: {
  actions: AlbumActions
  /** Whether the button is on the album's own page. */
  opened?: boolean
  className?: string
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon" aria-label={m.album_actions()} className={className} />}
      >
        <EllipsisIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-auto">
        <AlbumMenuItems actions={actions} opened={opened} Item={DropdownMenuItem} Separator={DropdownMenuSeparator} />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
