import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { DatabaseBackupIcon } from 'lucide-react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { createSnapshot, snapshotsQuery } from '@/lib/api/endpoints'
import { formatBytes, formatDateTime } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** The database snapshots in the data directory, newest first, and a way to make one now. */
export function SnapshotsCard() {
  const queryClient = useQueryClient()
  const snapshots = useQuery(snapshotsQuery)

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
          <ItemGroup aria-label={m.snapshots_title()} className="self-stretch">
            {snapshots.data.map((snapshot) => (
              <Item key={snapshot.name} role="listitem" size="sm" className="px-0">
                <ItemMedia variant="icon">
                  <DatabaseBackupIcon />
                </ItemMedia>
                <ItemContent>
                  <ItemTitle>{formatDateTime(snapshot.createdAt)}</ItemTitle>
                  <ItemDescription>{formatBytes(snapshot.size)}</ItemDescription>
                </ItemContent>
              </Item>
            ))}
          </ItemGroup>
        )}
      </CardContent>
    </Card>
  )
}
