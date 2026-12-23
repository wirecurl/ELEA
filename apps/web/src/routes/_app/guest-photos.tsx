import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { createFileRoute, Link, Outlet, useNavigate } from '@tanstack/react-router'
import { InboxIcon } from 'lucide-react'
import { useCallback, useMemo, useState } from 'react'

import { AssetGrid } from '@/components/grid/asset-grid'
import { useMenuKeys } from '@/components/grid/menu-keys'
import type { MenuTarget } from '@/components/grid/tile-context-menu'
import { BATCH_HEADER_HEIGHT, BatchHeader } from '@/components/guests/batch-header'
import { DecisionButton } from '@/components/guests/decision-button'
import { DECISION_KEYS, useGuestDecision } from '@/components/guests/use-guest-decision'
import { LoadError } from '@/components/load-error'
import { MediaUrlsContext } from '@/components/media-urls'
import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { PagePlaceholder } from '@/components/page-placeholder'
import { SelectionBar } from '@/components/selection/selection-bar'
import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { Button } from '@/components/ui/button'
import { ContextMenuContent, ContextMenuGroup, ContextMenuLabel } from '@/components/ui/context-menu'
import { Skeleton } from '@/components/ui/skeleton'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { ShortcutsOf } from '@/hooks/use-shortcuts'
import { guestFilesQuery, guestMediaUrls, guestSummaryQuery, meQuery } from '@/lib/api/endpoints'
import type { GuestFileFilter } from '@/lib/api/schema.gen'
import { type ActionEntry, runShortcut } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { guestNote, guestTileOf, type SentFile, sentFiles } from '@/lib/guests/owner'
import type { GridAsset } from '@/lib/timeline/layout'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/guest-photos')({
  staticData: { title: m.nav_guests },
  /** The refused files, or those that wait for a decision. */
  validateSearch: (search): { show?: 'refused' } => (search.show === 'refused' ? { show: 'refused' } : {}),
  component: GuestPhotos,
})

const SHORTCUTS: ShortcutsOf = () => [
  {
    title: m.shortcuts_grid(),
    items: [
      { keys: ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'], label: m.shortcuts_move() },
      { keys: ['Enter'], label: m.shortcuts_open() },
      { keys: ['Space'], label: m.shortcuts_pick() },
      { keys: ['Shift+Space', 'Shift+ArrowRight'], label: m.shortcuts_pick_range() },
      { keys: ['Escape'], label: m.selection_clear() },
      { keys: [DECISION_KEYS.accept], label: m.guests_accept() },
      { keys: [DECISION_KEYS.refuse], label: m.guests_refuse() },
    ],
  },
]

function GuestPhotos() {
  const show: GuestFileFilter = Route.useSearch().show ?? 'waiting'
  const summary = useQuery(guestSummaryQuery).data
  const list = useInfiniteQuery(guestFilesQuery(show))
  const [reveal, setReveal] = useState<RevealRequest>()
  const files = useMemo(() => sentFiles(list.data), [list.data])

  let content
  if (list.isError) {
    content = <LoadError error={list.error} onRetry={() => void list.refetch()} />
  } else if (!list.data) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-96" />
  } else if (files.length === 0 && !list.hasNextPage) {
    content = <Nothing show={show} enabled={summary?.enabled ?? true} />
  } else {
    content = (
      <>
        <p className="max-w-3xl text-sm text-pretty text-muted-foreground">
          {show === 'waiting' ? m.guests_note() : m.guests_refused_note()}
        </p>
        <GuestGrid
          key={show}
          files={files}
          show={show}
          hasMore={list.hasNextPage}
          loadingMore={list.isFetchingNextPage}
          onMore={list.fetchNextPage}
          reveal={reveal}
        />
      </>
    )
  }
  return (
    <MediaUrlsContext value={guestMediaUrls}>
      <RevealContext value={setReveal}>
        <div className="flex flex-1 flex-col gap-4 pt-1">
          {(show === 'refused' || (summary?.refused ?? 0) > 0) && (
            <ShowToggle show={show} waiting={summary?.waiting} refused={summary?.refused} />
          )}
          {content}
        </div>
        <Outlet />
      </RevealContext>
    </MediaUrlsContext>
  )
}

function ShowToggle({ show, waiting, refused }: { show: GuestFileFilter; waiting?: number; refused?: number }) {
  const navigate = useNavigate({ from: Route.fullPath })
  const options = [
    { value: 'waiting', label: m.guests_waiting(), count: waiting },
    { value: 'refused', label: m.guests_refused_tab(), count: refused },
  ]
  return (
    <ToggleGroup
      aria-label={m.guests_show()}
      variant="outline"
      size="sm"
      spacing={0}
      value={[show]}
      // One of them is always shown, so pressing it again changes nothing.
      onValueChange={([next]: unknown[]) => {
        if (next !== undefined) void navigate({ to: '.', search: next === 'refused' ? { show: 'refused' } : {} })
      }}
    >
      {options.map(({ value, label, count }) => (
        <ToggleGroupItem key={value} value={value}>
          {label}
          {count !== undefined && <span className="text-muted-foreground tabular-nums">{formatCount(count)}</span>}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}

function Nothing({ show, enabled }: { show: GuestFileFilter; enabled: boolean }) {
  const isAdmin = useQuery(meQuery).data?.isAdmin ?? false
  if (show === 'refused') {
    return (
      <PagePlaceholder
        icon={InboxIcon}
        title={m.guests_refused_empty_title()}
        description={m.guests_refused_empty_description()}
      />
    )
  }
  return (
    <PagePlaceholder
      icon={InboxIcon}
      title={m.guests_empty_title()}
      description={enabled ? m.guests_empty_description() : m.guests_disabled()}
      action={
        !enabled &&
        isAdmin && (
          <Button variant="outline" nativeButton={false} render={<Link to="/admin/guests" />}>
            {m.guests_enable_open()}
          </Button>
        )
      }
    />
  )
}

function GuestGrid({
  files,
  show,
  hasMore,
  loadingMore,
  onMore,
  reveal,
}: {
  files: readonly SentFile[]
  show: GuestFileFilter
  hasMore: boolean
  loadingMore: boolean
  onMore: () => Promise<unknown>
  reveal?: RevealRequest
}) {
  const { entries, dialog } = useGuestDecision(show)
  const tiles = useMemo(() => files.map(guestTileOf), [files])
  const byId = useMemo(() => new Map(files.map((file) => [file.id, file])), [files])
  const filesOf = (ids: readonly string[]) => ids.flatMap((id) => byId.get(id) ?? [])
  const more = useCallback(() => {
    if (!loadingMore) void onMore()
  }, [loadingMore, onMore])
  const note = useCallback(
    (tile: GridAsset) => {
      const file = byId.get(tile.id)
      return file && guestNote(file)
    },
    [byId],
  )
  const sections = useMemo(
    () => ({ height: BATCH_HEADER_HEIGHT, of: (tile: GridAsset) => byId.get(tile.id)?.batchId ?? '' }),
    [byId],
  )

  return (
    <>
      <AssetGrid
        assets={tiles}
        open={{ guests: show }}
        large
        shortcuts={SHORTCUTS}
        hasMore={hasMore}
        onMore={more}
        note={note}
        reveal={reveal}
        sections={sections}
        header={(tile, pickAll) => {
          const file = byId.get(tile.id)
          if (!file) return null
          const all = files.filter((other) => other.batchId === file.batchId)
          return (
            <BatchHeader
              batch={file.batch}
              deletedAt={show === 'waiting' ? file.deletedAt : undefined}
              menu={[entries(all, () => undefined)]}
              onPickAll={() => pickAll(all.map((other) => other.id))}
            />
          )
        }}
        selectionBar={(ids, clear) => (
          <GuestSelectionBar entries={entries(filesOf(ids), clear)} count={ids.length} onClear={clear} />
        )}
        menu={(target, clear) => (
          <GuestMenu
            target={target}
            entries={entries(filesOf(target.ids), () => {
              if (target.selection) clear()
            })}
          />
        )}
      />
      {dialog}
    </>
  )
}

function GuestSelectionBar({
  entries,
  count,
  onClear,
}: {
  entries: readonly ActionEntry[]
  count: number
  onClear: () => void
}) {
  return (
    <SelectionBar
      count={count}
      onClear={onClear}
      onKey={(event) => {
        if (runShortcut([entries], event)) event.preventDefault()
      }}
    >
      {entries.map((entry) => (
        <DecisionButton key={entry.key} entry={entry} />
      ))}
    </SelectionBar>
  )
}

function GuestMenu({ target, entries }: { target: MenuTarget; entries: readonly ActionEntry[] }) {
  useMenuKeys((event) => runShortcut([entries], event))
  return (
    <ContextMenuContent className={MENU_WIDTH}>
      {target.selection && target.ids.length > 1 && (
        <ContextMenuGroup>
          <ContextMenuLabel>{m.selection_count({ shown: formatCount(target.ids.length) })}</ContextMenuLabel>
        </ContextMenuGroup>
      )}
      <MenuEntries kind="context" groups={[entries]} />
    </ContextMenuContent>
  )
}
