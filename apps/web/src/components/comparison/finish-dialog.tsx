import { toast } from 'sonner'

import { UNDO_MS } from '@/components/corrections/use-correction'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { useAccess } from '@/hooks/use-access'
import type { Asset } from '@/lib/api/schema.gen'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

const counted = (count: number) => ({ count, shown: formatCount(count) })

/**
 * Asks what becomes of the photos taken out of the comparison: they stay, or go to the trash. `foreign` tells how many
 * more there are that are not the user's to delete.
 */
export function FinishDialog({
  open,
  onOpenChange,
  photos,
  foreign,
  onTrashed,
  onDone,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  photos: readonly Asset[]
  foreign: number
  onTrashed?: (ids: readonly string[]) => void
  /** Runs once it is decided. */
  onDone: () => void
}) {
  const access = useAccess()
  const command = useBatchedCommand()
  const count = photos.length
  const inShared = access?.sharedLibraryId !== undefined && photos.some((p) => p.libraryId === access.sharedLibraryId)

  const restore = async (ids: readonly string[]) => {
    const { done } = await command.send(ids, (assetIds) => ({ type: 'restore', assetIds }))
    if (done.length > 0) toast.success(m.trash_restored(counted(done.length)))
  }
  const trash = async () => {
    const { done, failed } = await command.send(
      photos.map(({ id }) => id),
      (assetIds) => ({ type: 'trash', assetIds }),
    )
    if (done.length > 0)
      toast.success(m.compare_trashed(counted(done.length)), {
        duration: UNDO_MS,
        action: { label: m.action_undo(), onClick: () => void restore(done) },
      })
    if (failed.length === 0) onDone()
    if (done.length > 0) onTrashed?.(done)
  }

  return (
    <AlertDialog open={open} onOpenChange={(next) => command.pending || onOpenChange(next)}>
      <AlertDialogContent className="data-[size=default]:sm:max-w-xl">
        <AlertDialogHeader>
          <AlertDialogTitle>{m.compare_finish_title(counted(count))}</AlertDialogTitle>
          <AlertDialogDescription>
            {[
              m.compare_finish_note(counted(count)),
              inShared ? m.trash_confirm_shared() : m.trash_confirm_personal(),
              foreign > 0 && m.compare_finish_foreign(counted(foreign)),
            ]
              .filter(Boolean)
              .join(' ')}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={command.pending}>{m.ui_cancel()}</AlertDialogCancel>
          <Button variant="outline" disabled={command.pending} onClick={onDone}>
            {m.compare_finish_leave()}
          </Button>
          <AlertDialogAction variant="destructive" disabled={command.pending} onClick={() => void trash()}>
            {command.pending && <Spinner data-icon="inline-start" />}
            {m.compare_finish_trash(counted(count))}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
