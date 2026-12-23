import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { DatabaseBackupIcon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { GoBackDialog } from '@/components/admin/go-back-dialog'
import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { createSnapshot, restoreQuery, snapshotsQuery } from '@/lib/api/endpoints'
import type { Snapshot } from '@/lib/api/schema.gen'
import { formatBytes, formatExactTime } from '@/lib/format'
import { isRestoring, describeSnapshot } from '@/lib/snapshots'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** The snapshots, newest first, each with what it holds and a way back to it, and a way to make one now. */
export function SnapshotsCard({ username }: { username: string }) {
  const queryClient = useQueryClient()
  const snapshots = useQuery(snapshotsQuery)
  const restoring = isRestoring(useQuery(restoreQuery).data)
  // Kept after closing, so the text does not vanish during the closing animation.
  const [chosen, setChosen] = useState<Snapshot>()
  const [open, setOpen] = useState(false)

  const create = useMutation({
    mutationFn: createSnapshot,
    onSuccess: () => toast.success(m.snapshots_created()),
    onError: toastError,
    // Making one may have deleted the oldest, so the list is read again rather than patched.
    onSettled: () => queryClient.invalidateQueries({ queryKey: snapshotsQuery.queryKey }),
  })

  return (
    <Card>
      <CardHeader>
        <CardTitle>{m.snapshots_title()}</CardTitle>
        <CardDescription>{m.snapshots_where()}</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col items-start gap-4">
        <Button type="button" variant="outline" disabled={create.isPending} onClick={() => create.mutate()}>
          {create.isPending && <Spinner data-icon="inline-start" />}
          {create.isPending ? m.snapshots_creating() : m.snapshots_create()}
        </Button>
        {snapshots.isPending ? (
          <Skeleton className="h-16 self-stretch" />
        ) : snapshots.isError ? (
          <LoadError error={snapshots.error} onRetry={() => void snapshots.refetch()} />
        ) : snapshots.data.length === 0 ? (
          <p className="text-sm text-muted-foreground">{m.snapshots_empty()}</p>
        ) : (
          <>
            <ItemGroup aria-label={m.snapshots_title()} className="self-stretch">
              {snapshots.data.map((snapshot) => (
                <Item key={snapshot.name} role="listitem" size="sm" className="px-0">
                  <ItemMedia variant="icon">
                    <DatabaseBackupIcon />
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>{formatExactTime(snapshot.createdAt)}</ItemTitle>
                    <ItemDescription className="line-clamp-none">
                      {describeSnapshot(snapshot)} · {formatBytes(snapshot.size)}
                    </ItemDescription>
                  </ItemContent>
                  {snapshot.contents && (
                    <ItemActions className="max-sm:basis-full max-sm:pl-7.5">
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={restoring}
                        aria-label={m.snapshot_go_back_to({ date: formatExactTime(snapshot.createdAt) })}
                        onClick={() => {
                          setChosen(snapshot)
                          setOpen(true)
                        }}
                      >
                        {m.snapshot_go_back()}
                      </Button>
                    </ItemActions>
                  )}
                </Item>
              ))}
            </ItemGroup>
            <p className="text-sm text-muted-foreground">{m.snapshots_files()}</p>
          </>
        )}
      </CardContent>
      {chosen && <GoBackDialog open={open} onOpenChange={setOpen} snapshot={chosen} username={username} />}
    </Card>
  )
}
