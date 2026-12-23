import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { albumsQuery, meQuery, noticesQuery, removeAlbumMember } from '@/lib/api/endpoints'
import type { Album } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** Leaves an album somebody else shares with the user, after asking. */
export function LeaveAlbumDialog({
  album,
  open,
  onOpenChange,
  onLeft,
}: {
  album: Album
  open: boolean
  onOpenChange: (open: boolean) => void
  onLeft?: () => void
}) {
  const queryClient = useQueryClient()
  const userId = useQuery(meQuery).data?.id
  const leave = useMutation({
    mutationFn: (id: string) => removeAlbumMember(album.id, id),
    onSuccess: () => {
      onOpenChange(false)
      toast.success(m.album_left())
      onLeft?.()
    },
    onError: toastError,
    onSettled: () =>
      Promise.all(
        [albumsQuery, noticesQuery].map(({ queryKey }) => queryClient.invalidateQueries({ queryKey: [...queryKey] })),
      ),
  })
  return (
    <ConfirmDialog
      open={open}
      onOpenChange={onOpenChange}
      confirmation={{
        title: m.album_leave_title({ album: album.name }),
        description: m.album_leave_description(),
        confirm: m.album_leave(),
        destructive: true,
      }}
      pending={leave.isPending}
      onConfirm={() => userId !== undefined && leave.mutate(userId)}
    />
  )
}
