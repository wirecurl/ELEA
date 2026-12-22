import { EllipsisIcon, PencilIcon, Trash2Icon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import type { Album } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { m } from '@/paraglide/messages'

import { AlbumNameDialog } from './album-name-dialog'

/** Renames or deletes an album, after asking. `onDeleted` follows the album going away. */
export function AlbumMenu({
  album,
  onDeleted,
  className,
}: {
  album: Album
  onDeleted?: () => void
  className?: string
}) {
  const command = useCommand()
  const [renaming, setRenaming] = useState(false)
  const [deleting, setDeleting] = useState(false)
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={<Button variant="ghost" size="icon" aria-label={m.album_actions()} className={className} />}
        >
          <EllipsisIcon />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onClick={() => setRenaming(true)}>
            <PencilIcon />
            {m.album_rename()}
          </DropdownMenuItem>
          <DropdownMenuItem variant="destructive" onClick={() => setDeleting(true)}>
            <Trash2Icon />
            {m.album_delete()}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <AlbumNameDialog
        open={renaming}
        onOpenChange={setRenaming}
        title={m.album_rename_title()}
        submit={m.album_rename()}
        initial={album.name}
        onSubmit={async (name) => {
          if (name !== album.name) await command.mutateAsync({ type: 'renameAlbum', albumId: album.id, name })
        }}
      />
      <ConfirmDialog
        open={deleting}
        onOpenChange={setDeleting}
        confirmation={{
          title: m.album_delete_title({ album: album.name }),
          description: m.album_delete_description(),
          confirm: m.album_delete(),
          destructive: true,
        }}
        pending={command.isPending}
        onConfirm={() =>
          command.mutate(
            { type: 'deleteAlbum', albumId: album.id },
            {
              onSuccess: () => {
                setDeleting(false)
                toast.success(m.album_deleted())
                onDeleted?.()
              },
            },
          )
        }
      />
    </>
  )
}
