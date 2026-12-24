import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ImportIcon, PencilIcon, PlayIcon, PlusIcon, SquareIcon, Trash2Icon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { ImmichSourceDialog } from '@/components/admin/immich-source-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { EntryContextMenu, EntryMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Empty, EmptyContent, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Progress } from '@/components/ui/progress'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { isApiError } from '@/lib/api/client'
import {
  deleteImmichSource,
  immichSourcesQuery,
  runImmichSource,
  stopImmichSource,
  usersQuery,
} from '@/lib/api/endpoints'
import type { ImmichImport, ImmichSource } from '@/lib/api/schema.gen'
import type { ActionEntry, EntryGroups } from '@/lib/entries'
import { formatCount, formatDateTime } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** How often the list is read again while a run is queued or running. */
export const POLL_MS = 2000

const isBusy = (source: ImmichSource) => source.import.state !== 'idle'

/** The Immich accounts imported into users' personal libraries, with the state of their runs. */
export function ImmichSourcesSection() {
  const queryClient = useQueryClient()
  const sources = useQuery({
    ...immichSourcesQuery,
    refetchInterval: (query) => (query.state.data?.some(isBusy) ? POLL_MS : false),
  })
  const users = useQuery(usersQuery)
  const [editing, setEditing] = useState<ImmichSource>()
  const [dialogOpen, setDialogOpen] = useState(false)
  const [deleting, setDeleting] = useState<ImmichSource>()
  const [confirming, setConfirming] = useState(false)

  const refresh = () => queryClient.invalidateQueries({ queryKey: immichSourcesQuery.queryKey })
  const replace = (changed: ImmichSource) =>
    queryClient.setQueryData(immichSourcesQuery.queryKey, (list) =>
      list?.map((source) => (source.id === changed.id ? changed : source)),
    )

  const run = useMutation({
    mutationFn: (source: ImmichSource) => runImmichSource(source.id),
    onSuccess: (changed) => {
      replace(changed)
      toast.success(m.immich_run_started({ name: changed.user.name }))
    },
    onError: async (error) => {
      toastError(error)
      await refresh()
    },
  })

  const stop = useMutation({
    mutationFn: (source: ImmichSource) => stopImmichSource(source.id),
    onSuccess: (changed) => {
      replace(changed)
      const name = changed.user.name
      toast.success(
        changed.import.state === 'stopping' ? m.immich_stop_requested({ name }) : m.immich_stopped({ name }),
      )
    },
    onError: async (error) => {
      toastError(error)
      await refresh()
    },
  })

  const remove = useMutation({
    mutationFn: (source: ImmichSource) => deleteImmichSource(source.id),
    onSuccess: (_, source) => toast.success(m.immich_deleted({ name: source.user.name })),
    onError: (error, source) => {
      // Gone already is what was asked for.
      if (isApiError(error, 'immich_source_not_found')) toast.success(m.immich_deleted({ name: source.user.name }))
      else toastError(error)
    },
    onSettled: async () => {
      setConfirming(false)
      await refresh()
    },
  })

  const taken = new Set(sources.data?.map((source) => source.user.id))
  const candidates = (users.data ?? []).filter((user) => !user.disabled && !taken.has(user.id))

  const openDialog = (source: ImmichSource | undefined) => {
    setEditing(source)
    setDialogOpen(true)
  }

  return (
    <Section
      title={m.immich_title()}
      description={m.immich_description()}
      action={
        <IconButton
          label={m.immich_add()}
          disabled={!sources.isSuccess || !users.isSuccess}
          onClick={() => openDialog(undefined)}
        >
          <PlusIcon />
        </IconButton>
      }
    >
      {sources.isPending ? (
        <Skeleton className="h-28" />
      ) : sources.isError ? (
        <LoadError error={sources.error} onRetry={() => void sources.refetch()} />
      ) : sources.data.length === 0 ? (
        <Empty className="border border-dashed p-6">
          <EmptyHeader>
            <EmptyTitle className="text-sm font-normal text-muted-foreground">{m.immich_empty()}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button disabled={!users.isSuccess} onClick={() => openDialog(undefined)}>
              {m.immich_add()}
            </Button>
          </EmptyContent>
        </Empty>
      ) : (
        <ItemGroup>
          {sources.data.map((source) => (
            <SourceItem
              key={source.id}
              source={source}
              starting={run.isPending && run.variables?.id === source.id}
              stopping={stop.isPending && stop.variables?.id === source.id}
              onRun={() => run.mutate(source)}
              onStop={() => stop.mutate(source)}
              onEdit={() => openDialog(source)}
              onDelete={() => {
                setDeleting(source)
                setConfirming(true)
              }}
            />
          ))}
        </ItemGroup>
      )}
      {users.isError && <LoadError error={users.error} onRetry={() => void users.refetch()} />}
      <ImmichSourceDialog
        open={dialogOpen}
        onOpenChange={setDialogOpen}
        source={editing}
        candidates={candidates}
        onSaved={(saved, added) => {
          toast.success(added ? m.immich_added({ name: saved.user.name }) : m.immich_saved({ name: saved.user.name }))
          void refresh()
        }}
      />
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={remove.isPending}
        onConfirm={() => deleting && remove.mutate(deleting)}
        confirmation={
          deleting && {
            title: m.immich_delete_title({ name: deleting.user.name }),
            description: m.immich_delete_description({ name: deleting.user.name }),
            confirm: m.immich_delete(),
            destructive: true,
          }
        }
      />
    </Section>
  )
}

function SourceItem({
  source,
  starting,
  stopping,
  onRun,
  onStop,
  onEdit,
  onDelete,
}: {
  source: ImmichSource
  starting: boolean
  stopping: boolean
  onRun: () => void
  onStop: () => void
  onEdit: () => void
  onDelete: () => void
}) {
  const name = source.user.name
  const { state, lastError } = source.import
  const runs: ActionEntry[] = []
  if (state === 'idle' && !starting) runs.push({ key: 'run', label: m.immich_run(), icon: PlayIcon, run: onRun })
  if ((state === 'queued' || state === 'running') && !stopping)
    runs.push({ key: 'stop', label: m.immich_stop(), icon: SquareIcon, run: onStop })
  const groups: EntryGroups = [
    [...runs, { key: 'edit', label: m.immich_edit(), icon: PencilIcon, run: onEdit }],
    [{ key: 'delete', label: m.immich_delete(), icon: Trash2Icon, destructive: true, run: onDelete }],
  ]
  return (
    <EntryContextMenu groups={groups} render={<Item role="listitem" variant="outline" />}>
      <ItemMedia variant="icon">
        <ImportIcon />
      </ItemMedia>
      <ItemContent className="min-w-0 flex-[1_1_14rem]">
        <ItemTitle className="flex-wrap">
          <span className="truncate">{name}</span>
          {state === 'queued' && <Badge variant="secondary">{m.immich_state_queued()}</Badge>}
          {state === 'running' && (
            <Badge>
              <Spinner data-icon="inline-start" />
              {m.immich_state_running()}
            </Badge>
          )}
          {state === 'stopping' && (
            <Badge variant="secondary">
              <Spinner data-icon="inline-start" />
              {m.immich_state_stopping()}
            </Badge>
          )}
        </ItemTitle>
        <ItemDescription className="line-clamp-none wrap-anywhere">
          {m.immich_account({ name: source.immichUserName, url: source.baseUrl })}
          <br />
          <LastRun run={source.import} />
        </ItemDescription>
        {(state === 'running' || state === 'stopping') && <RunProgress run={source.import} name={name} />}
        {lastError && (
          <div className="mt-1 flex flex-col gap-1 text-sm">
            <span className="text-muted-foreground">{m.immich_last_error()}</span>
            <code className="rounded-lg bg-muted px-2 py-1 font-mono text-xs whitespace-pre-wrap wrap-anywhere">
              {lastError}
            </code>
          </div>
        )}
      </ItemContent>
      <ItemActions className="ml-auto">
        {state === 'idle' ? (
          <Button variant="outline" size="sm" disabled={starting} onClick={onRun}>
            {starting ? <Spinner data-icon="inline-start" /> : <PlayIcon data-icon="inline-start" />}
            {m.immich_run()}
          </Button>
        ) : (
          <Button variant="outline" size="sm" disabled={state === 'stopping' || stopping} onClick={onStop}>
            {stopping ? <Spinner data-icon="inline-start" /> : <SquareIcon data-icon="inline-start" />}
            {m.immich_stop()}
          </Button>
        )}
        <EntryMenu label={m.immich_actions({ name })} groups={groups} />
      </ItemActions>
    </EntryContextMenu>
  )
}

function LastRun({ run }: { run: ImmichImport }) {
  if (!run.startedAt) return m.immich_never_run()
  const counts = m.immich_counts({
    imported: formatCount(run.imported),
    skipped: formatCount(run.skipped),
    failed: formatCount(run.failed),
  })
  return (
    <>
      {run.finishedAt
        ? (run.stopped ? m.immich_last_run_stopped : m.immich_last_run)({
            started: formatDateTime(run.startedAt),
            finished: formatDateTime(run.finishedAt),
          })
        : m.immich_running_since({ date: formatDateTime(run.startedAt) })}
      <br />
      {counts}
    </>
  )
}

/** How far the running run is through the assets Immich counted when it started. */
function RunProgress({ run, name }: { run: ImmichImport; name: string }) {
  const { total } = run
  if (total == null || run.finishedAt) return null
  const done = run.imported + run.skipped + run.failed
  // Assets added in Immich while the run goes on are checked too, so done may pass the total.
  const shown = Math.min(done, total)
  return (
    <div className="mt-2 flex w-full max-w-md flex-col gap-1.5 text-sm">
      <span className="text-muted-foreground tabular-nums">
        {m.immich_progress({ done: formatCount(shown), total: formatCount(total) })}
      </span>
      <Progress
        value={total === 0 ? 100 : Math.floor((shown / total) * 100)}
        aria-label={m.immich_progress_label({ name })}
      />
    </div>
  )
}
