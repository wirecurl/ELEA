import { useMutation, useQuery } from '@tanstack/react-query'

import { useUndoable } from '@/components/corrections/use-correction'
import { LoadError } from '@/components/load-error'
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
import { Spinner } from '@/components/ui/spinner'
import { moveAssets, previewHiding } from '@/lib/api/endpoints'
import type { PhotoToHide } from '@/lib/api/schema.gen'
import { inBatches } from '@/lib/commands/send'
import { sendAndReport } from '@/lib/commands/use-batched-command'
import { drawnEdits, releaseDrawnEdits } from '@/lib/drawn-edits'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** What hiding any number of assets comes to. */
async function weigh(ids: readonly string[]) {
  // Every batch that holds a part of a stack tells of all its photos.
  const photos = new Map<string | undefined, PhotoToHide>()
  for (const batch of inBatches(ids)) {
    for (const photo of (await previewHiding(batch)).photos) photos.set(photo.assetIds[0], photo)
  }
  const told = [...photos.values()]
  const asked = new Set(ids)
  return {
    along: told.filter(({ assetIds }) => !assetIds.some((id) => asked.has(id))).length,
    inSharedLibrary: told.filter(({ inSharedLibrary }) => inSharedLibrary).length,
    contributed: told.flatMap(({ contributed }) => contributed),
    leavingAlbums: told.filter(({ leavesAlbums }) => leavesAlbums).length,
  }
}

/**
 * Hides assets after saying who else sees them and who no longer will; those the user added to the shared library can
 * go back to their own first. `ids` is kept by the caller after closing. `onHidden` follows once all are hidden.
 */
export function HideDialog({
  open,
  onOpenChange,
  ids,
  onHidden,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  ids: readonly string[]
  onHidden: () => void
}) {
  // Asked anew each time, as others share and unshare meanwhile.
  const preview = useQuery({ queryKey: ['hiding', ids], queryFn: () => weigh(ids), enabled: open, gcTime: 0 })
  const hiding = useUndoable((commandId) => ({ type: 'undoHide', commandId }))
  const move = useMutation({
    mutationFn: (contributed: readonly string[]) =>
      sendAndReport(contributed, (assetIds) => moveAssets({ assetIds, target: 'personal' })),
  })
  const pending = hiding.pending || move.isPending
  const counted = (count: number) => ({ count, shown: formatCount(count) })

  const hide = () =>
    hiding.correct(
      ids,
      (assetIds) => ({ type: 'hide', assetIds }),
      (count) => m.hide_done(counted(count)),
      {
        onApplied: ({ done, failed }) => {
          if (done.length > 0) onOpenChange(false)
          releaseDrawnEdits([...drawnEdits()].filter(([id]) => done.includes(id)))
          if (failed.length === 0) onHidden()
        },
      },
    )
  const moveAndHide = async (contributed: readonly string[]) => {
    const { failed } = await move.mutateAsync(contributed)
    // What stays in the shared library would go on being seen, which is not what was asked for.
    if (failed.length === 0) await hide()
    else await preview.refetch()
  }

  const weighed = preview.data
  return (
    <AlertDialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{m.hide_title(counted(ids.length))}</AlertDialogTitle>
          <AlertDialogDescription>{m.hide_description()}</AlertDialogDescription>
        </AlertDialogHeader>
        {preview.isError ? (
          <LoadError error={preview.error} onRetry={() => void preview.refetch()} />
        ) : (
          weighed &&
          weighed.along + weighed.inSharedLibrary + weighed.leavingAlbums > 0 && (
            <ul className="flex list-disc flex-col gap-1 pl-5 text-sm text-pretty">
              {weighed.along > 0 && <li>{m.hide_along(counted(weighed.along))}</li>}
              {weighed.inSharedLibrary > 0 && <li>{m.hide_shared(counted(weighed.inSharedLibrary))}</li>}
              {weighed.leavingAlbums > 0 && <li>{m.hide_leaving(counted(weighed.leavingAlbums))}</li>}
            </ul>
          )
        )}
        <AlertDialogFooter>
          <AlertDialogCancel disabled={pending}>{m.ui_cancel()}</AlertDialogCancel>
          {weighed && weighed.contributed.length > 0 && (
            <AlertDialogAction
              variant="outline"
              disabled={pending}
              onClick={() => void moveAndHide(weighed.contributed)}
            >
              {move.isPending && <Spinner data-icon="inline-start" />}
              {m.hide_move()}
            </AlertDialogAction>
          )}
          <AlertDialogAction disabled={pending || !weighed} onClick={() => void hide()}>
            {(preview.isFetching || hiding.pending) && <Spinner data-icon="inline-start" />}
            {m.action_hide()}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
