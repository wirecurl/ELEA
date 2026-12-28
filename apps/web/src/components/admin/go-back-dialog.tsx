import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon } from 'lucide-react'
import { useState } from 'react'

import { ConfirmIdentityDialog } from '@/components/account/confirm-identity-dialog'
import { LoadError } from '@/components/load-error'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Spinner } from '@/components/ui/spinner'
import { isApiError } from '@/lib/api/client'
import { goBack, restoreQuery, snapshotChangesQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Snapshot, SnapshotChanges } from '@/lib/api/schema.gen'
import { formatCount, formatDate, formatExactTime, formatList } from '@/lib/format'
import { snapshotReason } from '@/lib/snapshots'
import { m } from '@/paraglide/messages'

/** Shows what going back to `snapshot` changes and starts it, after the admin confirmed who they are. */
export function GoBackDialog({
  open,
  onOpenChange,
  snapshot,
  username,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  snapshot: Snapshot
  username: string
}) {
  const queryClient = useQueryClient()
  const [confirming, setConfirming] = useState(false)
  const changes = useQuery({ ...snapshotChangesQuery(snapshot.name), enabled: open })
  const reason = snapshotReason(snapshot)
  const album = m.restore_album({ date: formatDate(snapshot.createdAt) })

  const start = useMutation({
    mutationFn: () => goBack(snapshot.name, album),
    onSuccess: (restore) => {
      queryClient.setQueryData(restoreQuery.queryKey, restore)
      onOpenChange(false)
    },
    onError: (error) => {
      if (isApiError(error, 'confirmation_required')) setConfirming(true)
    },
  })
  const failed = start.isError && !isApiError(start.error, 'confirmation_required')

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (start.isPending) return
        if (!next) start.reset()
        onOpenChange(next)
      }}
    >
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{m.restore_title({ date: formatExactTime(snapshot.createdAt) })}</DialogTitle>
          <DialogDescription>
            {reason && <span className="block">{reason}.</span>}
            {m.restore_description()}
          </DialogDescription>
        </DialogHeader>
        {changes.isError ? (
          <LoadError error={changes.error} onRetry={() => void changes.refetch()} />
        ) : changes.isFetching || changes.data === undefined ? (
          <p role="status" className="flex items-center gap-2 text-muted-foreground">
            <Spinner />
            {m.restore_comparing()}
          </p>
        ) : (
          <ul className="flex list-disc flex-col gap-2 pl-5">
            {changeLines(changes.data, album).map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
        )}
        <p className="text-muted-foreground">{m.restore_undo_hint()}</p>
        {failed && (
          <Alert variant="destructive">
            <CircleAlertIcon />
            <AlertDescription>{errorMessage(start.error)}</AlertDescription>
          </Alert>
        )}
        <DialogFooter>
          <DialogClose render={<Button variant="outline" disabled={start.isPending} />}>{m.ui_cancel()}</DialogClose>
          <Button
            variant="destructive"
            disabled={!changes.isSuccess || changes.isFetching || start.isPending}
            onClick={() => start.mutate()}
          >
            {start.isPending && <Spinner data-icon="inline-start" />}
            {m.restore_confirm()}
          </Button>
        </DialogFooter>
        <ConfirmIdentityDialog
          open={confirming}
          onOpenChange={setConfirming}
          username={username}
          reason={m.confirm_reason_restore()}
          returnTo="/admin/backups"
          onConfirmed={() => {
            setConfirming(false)
            start.mutate()
          }}
        />
      </DialogContent>
    </Dialog>
  )
}

/** What changes, in words, leaving out what does not happen. */
function changeLines(changes: SnapshotChanges, album: string): string[] {
  const line = (count: number, text: (values: { count: number; shown: string }) => string) =>
    count > 0 ? [text({ count, shown: formatCount(count) })] : []
  const people = (names: string[], text: (values: { count: number; names: string }) => string) =>
    names.length > 0 ? [text({ count: names.length, names: formatList(names) })] : []
  const lines = [
    ...line(changes.photosBack, m.restore_photos_back),
    ...line(changes.photosLost, m.restore_photos_lost),
    ...line(changes.photosSince, (values) => m.restore_photos_since({ ...values, album })),
    ...line(changes.photosTrashed, m.restore_photos_trashed),
    ...line(changes.photosChanged, m.restore_photos_changed),
    ...people(changes.membersBack, m.restore_members_back),
    ...people(changes.membersOut, m.restore_members_out),
    ...line(changes.albumsBack, m.restore_albums_back),
    ...line(changes.albumsUndone, m.restore_albums_undone),
    ...line(changes.linksEnded, m.restore_links_ended),
    ...line(changes.sharesEnded, m.restore_shares_ended),
    ...line(changes.devicesSignedOut, m.restore_devices),
  ]
  return lines.length > 0 ? lines : [m.restore_same()]
}
