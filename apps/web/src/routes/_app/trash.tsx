import { useInfiniteQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { BellIcon, RotateCcwIcon, Trash2Icon } from 'lucide-react'
import { useCallback, useMemo, useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { AssetGrid, type AssetPages } from '@/components/grid/asset-grid'
import { LeadingText } from '@/components/leading-text'
import { LoadError } from '@/components/load-error'
import { MenuShortcuts } from '@/components/grid/menu-keys'
import { blockedStarKeys } from '@/components/labels/use-star-keys'
import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { PagePlaceholder } from '@/components/page-placeholder'
import { useEmptyTrash } from '@/components/use-empty-trash'
import { ActionButton } from '@/components/selection/action-button'
import { SelectionBar } from '@/components/selection/selection-bar'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { ContextMenuContent, ContextMenuGroup, ContextMenuLabel } from '@/components/ui/context-menu'
import { Skeleton } from '@/components/ui/skeleton'
import { useAccess } from '@/hooks/use-access'
import { trashQuery } from '@/lib/api/endpoints'
import type { TimelineAsset, TrashedAsset } from '@/lib/api/schema.gen'
import { tileOf } from '@/lib/assets'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { runShortcut } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { mayDeletePermanently, type Viewer } from '@/lib/permissions'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/trash')({
  staticData: { title: m.nav_trash },
  /** `notice` narrows the trash to what one of the user's notices names. */
  validateSearch: (search): { notice?: string } => (typeof search.notice === 'string' ? { notice: search.notice } : {}),
  component: Trash,
})

function Trash() {
  const { notice } = Route.useSearch()
  const trash = useInfiniteQuery(trashQuery(notice))
  const access = useAccess()
  const emptying = useEmptyTrash()

  let content
  if (trash.isError) {
    content = <LoadError error={trash.error} onRetry={() => void trash.refetch()} />
  } else if (!trash.data || !access) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-48" />
  } else if (trash.data.pages[0]?.assets.length === 0) {
    content = notice ? (
      <PagePlaceholder
        icon={Trash2Icon}
        title={m.trash_notice_empty_title()}
        description={m.trash_notice_empty_description()}
      />
    ) : (
      <PagePlaceholder icon={Trash2Icon} title={m.trash_empty_title()} description={m.trash_empty_description()} />
    )
  } else {
    content = (
      <>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <p className="min-w-48 flex-1 text-sm text-pretty text-muted-foreground">{m.trash_note()}</p>
          {!notice && (
            <Button variant="destructive" onClick={emptying.entry.run}>
              <Trash2Icon data-icon="inline-start" />
              {emptying.entry.label}
            </Button>
          )}
        </div>
        <TrashGrid entries={trash.data.pages.flatMap((page) => page.assets)} viewer={access} pages={trash} />
      </>
    )
  }
  return (
    <div className="flex flex-1 flex-col gap-4 pt-1">
      {notice && (
        <Alert>
          <BellIcon />
          <AlertDescription>{m.trash_notice_filter()}</AlertDescription>
          <LeadingText className="col-start-2 justify-self-start" render={<Link to="/trash" />}>
            {m.trash_notice_show_all()}
          </LeadingText>
        </Alert>
      )}
      {content}
      {emptying.dialog}
    </div>
  )
}

function TrashGrid({
  entries,
  viewer,
  pages,
}: {
  entries: readonly TrashedAsset[]
  viewer: Viewer
  pages: AssetPages
}) {
  const command = useBatchedCommand()
  // Kept after closing, so the dialog's text stays while it fades out.
  const [confirming, setConfirming] = useState<{ ids: readonly string[]; clear: () => void }>()
  const [confirmOpen, setConfirmOpen] = useState(false)
  // The trash offers no favourite action, so its tiles leave out the heart; their foot shows the days left.
  const tiles = useMemo(() => entries.map((entry) => ({ ...tileOf(entry.asset), favourite: false })), [entries])
  const byId = useMemo(() => new Map(entries.map((entry) => [entry.asset.id, entry])), [entries])

  const note = useCallback(
    (tile: TimelineAsset) => {
      const entry = byId.get(tile.id)
      if (!entry) return undefined
      const left =
        entry.daysLeft === 0
          ? m.trash_due()
          : m.trash_days_left({ count: entry.daysLeft, shown: formatCount(entry.daysLeft) })
      return entry.trashedBy.id === viewer.userId
        ? left
        : `${left} · ${m.trash_deleted_by({ name: entry.trashedBy.name })}`
    },
    [byId, viewer.userId],
  )

  const deletable = (ids: readonly string[]) =>
    ids.every((id) => {
      const entry = byId.get(id)
      return entry !== undefined && mayDeletePermanently(entry.asset, viewer)
    })
  const restore = async (ids: readonly string[], onRestored: () => void) => {
    const { done, failed } = await command.send(ids, (assetIds) => ({ type: 'restore', assetIds }))
    if (done.length > 0) toast.success(m.trash_restored({ count: done.length, shown: formatCount(done.length) }))
    if (failed.length === 0) onRestored()
  }
  const askDelete = (ids: readonly string[], onDeleted: () => void) => {
    setConfirming({ ids, clear: onDeleted })
    setConfirmOpen(true)
  }

  const deleteConfirmed = async () => {
    if (!confirming) return
    const { failed } = await command.send(confirming.ids, (assetIds) => ({ type: 'deletePermanently', assetIds }), {
      // Before the tiles go, so the dialog can give the focus back to one of them.
      onApplied: ({ done }) => {
        if (done.length === 0) return
        toast.success(m.trash_deleted({ count: done.length, shown: formatCount(done.length) }))
        setConfirmOpen(false)
      },
    })
    if (failed.length === 0) confirming.clear()
  }

  const count = confirming?.ids.length ?? 0
  return (
    <>
      <AssetGrid
        assets={tiles}
        pages={pages}
        note={note}
        selectionBar={(ids, clear) => (
          <SelectionBar
            count={ids.length}
            onClear={clear}
            onKey={(event) => {
              if (runShortcut([blockedStarKeys(m.stars_trashed())], event)) event.preventDefault()
            }}
          >
            <ActionButton label={m.trash_restore()} icon={RotateCcwIcon} onClick={() => void restore(ids, clear)} />
            <ActionButton
              label={m.trash_delete()}
              icon={Trash2Icon}
              blocked={deletable(ids) ? undefined : m.trash_delete_forbidden()}
              onClick={() => askDelete(ids, clear)}
            />
          </SelectionBar>
        )}
        menu={(target, clear) => {
          const done = () => {
            if (target.selection) clear()
          }
          return (
            <>
              <MenuShortcuts entries={blockedStarKeys(m.stars_trashed())} />
              <ContextMenuContent className={MENU_WIDTH}>
                {target.selection && target.ids.length > 1 && (
                  <ContextMenuGroup>
                    <ContextMenuLabel>{m.selection_count({ shown: formatCount(target.ids.length) })}</ContextMenuLabel>
                  </ContextMenuGroup>
                )}
                <MenuEntries
                  kind="context"
                  groups={[
                    [
                      {
                        key: 'restore',
                        label: m.trash_restore(),
                        icon: RotateCcwIcon,
                        run: () => void restore(target.ids, done),
                      },
                    ],
                    [
                      {
                        key: 'delete',
                        label: m.menu_delete_permanently(),
                        icon: Trash2Icon,
                        destructive: true,
                        blocked: deletable(target.ids) ? undefined : m.trash_delete_forbidden(),
                        run: () => askDelete(target.ids, done),
                      },
                    ],
                  ]}
                />
              </ContextMenuContent>
            </>
          )
        }}
      />
      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={setConfirmOpen}
        pending={command.pending}
        confirmation={{
          title: m.trash_delete_title({ count, shown: formatCount(count) }),
          description: m.trash_delete_description(),
          confirm: m.trash_delete(),
          destructive: true,
          focusConfirm: true,
        }}
        onConfirm={() => void deleteConfirmed()}
      />
    </>
  )
}
