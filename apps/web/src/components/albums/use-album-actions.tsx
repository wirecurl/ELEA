import { useNavigate } from '@tanstack/react-router'
import { useState } from 'react'
import { toast } from 'sonner'

import { AlbumLinksDialog } from '@/components/albums/album-links-dialog'
import { AlbumMembersDialog } from '@/components/albums/album-members-dialog'
import { LeaveAlbumDialog } from '@/components/albums/leave-album-dialog'
import { EditSmartAlbumDialog } from '@/components/albums/smart-album-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { NameDialog } from '@/components/name-dialog'
import { usePinEntries } from '@/components/pins/use-pin-entries'
import { useSlideshow } from '@/components/slideshow/use-slideshow'
import type { Album } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { m } from '@/paraglide/messages'

export type AlbumActions = ReturnType<typeof useAlbumActions>

/**
 * Opening an album, a slideshow of it, pinning it, renaming it, changing what fills it, sharing it with users or by link
 * and deleting it after asking, or leaving one of somebody else, with their dialogs; `dialogs` must
 * stay rendered while they are open. `onGone` follows the album going away.
 */
export function useAlbumActions(album: Album, onGone?: () => void) {
  const command = useCommand()
  const navigate = useNavigate()
  const slideshow = useSlideshow({ albumId: album.id })
  const pinEntries = usePinEntries()
  const [renaming, setRenaming] = useState(false)
  const [editing, setEditing] = useState(false)
  const [members, setMembers] = useState(false)
  const [links, setLinks] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [leaving, setLeaving] = useState(false)
  return {
    /** Whether the album is the user's; the owner alone renames, shares and deletes it, the others leave it. */
    owned: album.role === 'owner',
    /** Whether it fills itself by criteria the user may change. */
    smart: album.smart && album.role === 'owner',
    open: () => void navigate({ to: '/albums/$albumId', params: { albumId: album.id } }),
    /** Missing for an album without photos. */
    showSlides: album.assetCount > 0 ? () => slideshow.start() : undefined,
    pin: pinEntries({ kind: 'album', albumId: album.id }),
    rename: () => setRenaming(true),
    editCriteria: () => setEditing(true),
    showMembers: () => setMembers(true),
    shareLink: () => setLinks(true),
    askDelete: () => setDeleting(true),
    askLeave: () => setLeaving(true),
    dialogs: (
      <>
        {slideshow.dialog}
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
        <EditSmartAlbumDialog album={album} open={editing} onOpenChange={setEditing} />
        <AlbumMembersDialog album={album} open={members} onOpenChange={setMembers} />
        <AlbumLinksDialog album={album} open={links} onOpenChange={setLinks} />
        <LeaveAlbumDialog album={album} open={leaving} onOpenChange={setLeaving} onLeft={onGone} />
        <ConfirmDialog
          open={deleting}
          onOpenChange={setDeleting}
          confirmation={{
            title: m.album_delete_title({ album: album.name }),
            description: [m.album_delete_description(), album.memberCount > 0 && m.album_delete_shared()]
              .filter(Boolean)
              .join(' '),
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
                  onGone?.()
                },
              },
            )
          }
        />
      </>
    ),
  }
}
