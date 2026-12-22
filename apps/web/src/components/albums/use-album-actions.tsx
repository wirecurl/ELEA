import { useState } from 'react'
import { toast } from 'sonner'

import { AlbumLinksDialog } from '@/components/albums/album-links-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { NameDialog } from '@/components/name-dialog'
import type { Album } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { m } from '@/paraglide/messages'

export type AlbumActions = ReturnType<typeof useAlbumActions>

/**
 * Renaming an album, sharing it by link and deleting it after asking, with their dialogs; `dialogs` must stay
 * rendered while they are open. `onDeleted` follows the album going away.
 */
export function useAlbumActions(album: Album, onDeleted?: () => void) {
  const command = useCommand()
  const [renaming, setRenaming] = useState(false)
  const [sharing, setSharing] = useState(false)
  const [deleting, setDeleting] = useState(false)
  return {
    rename: () => setRenaming(true),
    share: () => setSharing(true),
    askDelete: () => setDeleting(true),
    dialogs: (
      <>
        <NameDialog
          open={renaming}
          onOpenChange={setRenaming}
          title={m.album_rename_title()}
          submit={m.album_rename()}
          initial={album.name}
          onSubmit={async (name) => {
            if (name !== album.name) await command.mutateAsync({ type: 'renameAlbum', albumId: album.id, name })
          }}
        />
        <AlbumLinksDialog album={album} open={sharing} onOpenChange={setSharing} />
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
    ),
  }
}
