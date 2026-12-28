import { useInfiniteQuery, useQueryClient, useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute, useLocation, useNavigate, useRouter } from '@tanstack/react-router'
import { CircleAlertIcon, EyeOffIcon, LockIcon } from 'lucide-react'
import { useCallback, useEffect, useMemo, useState } from 'react'

import { ConfirmIdentityDialog } from '@/components/account/confirm-identity-dialog'
import { AssetGrid, type AssetPages } from '@/components/grid/asset-grid'
import { hiddenGridShortcuts } from '@/components/grid/grid-shortcuts'
import { HeaderActions } from '@/components/header-actions'
import { HiddenViewer } from '@/components/hidden/hidden-viewer'
import { useHiddenActions } from '@/components/hidden/use-hidden-actions'
import { useIdleLock } from '@/components/hidden/use-idle-lock'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { MediaUrlsContext } from '@/components/media-urls'
import { MenuShortcuts } from '@/components/grid/menu-keys'
import { blockedStarKeys } from '@/components/labels/use-star-keys'
import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { PagePlaceholder } from '@/components/page-placeholder'
import { EntryButton } from '@/components/selection/entry-buttons'
import { SelectionBar } from '@/components/selection/selection-bar'
import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { ContextMenuContent, ContextMenuGroup, ContextMenuLabel } from '@/components/ui/context-menu'
import { Skeleton } from '@/components/ui/skeleton'
import { backToGrid } from '@/components/viewer/back-to-grid'
import { isApiError } from '@/lib/api/client'
import { hiddenMediaUrls, hiddenQuery, meQuery } from '@/lib/api/endpoints'
import { codeMessage } from '@/lib/api/errors'
import type { HiddenAsset, TimelineAsset } from '@/lib/api/schema.gen'
import { errorCode } from '@/lib/error-code'
import { runShortcut } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { forgetHidden, lockHidden } from '@/lib/hidden-area'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/hidden')({
  staticData: { title: m.nav_hidden },
  // A provider that confirmed the user, or failed to, sends the browser back here with `oidc` or `oidcError`.
  validateSearch: (search): { oidcError?: string } => ({ oidcError: errorCode(search.oidcError) }),
  onLeave: ({ context }) => lockHidden(context.queryClient),
  component: Hidden,
})

/** What the user hides, behind a confirmation that it is them, for as long as they are there. */
function Hidden() {
  const queryClient = useQueryClient()
  const navigate = useNavigate({ from: Route.fullPath })
  const { oidcError } = Route.useSearch()
  const [failure, setFailure] = useState(oidcError)
  useEffect(() => {
    if (oidcError !== undefined) void navigate({ to: '/hidden', search: {}, replace: true })
  }, [oidcError, navigate])
  const [locked, setLocked] = useState(false)
  const area = useInfiniteQuery({ ...hiddenQuery, enabled: !locked })
  if (!locked && isApiError(area.error, 'confirmation_required')) setLocked(true)
  // The server had closed the area by itself.
  useEffect(() => {
    if (locked) forgetHidden(queryClient)
  }, [locked, queryClient])

  const isOpen = !locked && area.data !== undefined
  const lock = () => {
    lockHidden(queryClient)
    setLocked(true)
  }
  useIdleLock(isOpen, lock, () => setLocked(true))

  if (locked) {
    return (
      <Locked
        failure={failure}
        onUnlocked={() => {
          setFailure(undefined)
          setLocked(false)
        }}
      />
    )
  }
  if (!area.data) {
    return area.isError ? (
      <LoadError error={area.error} onRetry={() => void area.refetch()} />
    ) : (
      <Skeleton role="status" aria-label={m.ui_loading()} className="mt-1 h-48" />
    )
  }
  return (
    <>
      <HeaderActions>
        <IconButton label={m.hidden_lock()} onClick={lock}>
          <LockIcon />
        </IconButton>
      </HeaderActions>
      <Area entries={area.data.pages.flatMap((page) => page.assets)} pages={area} />
    </>
  )
}

function Locked({ failure, onUnlocked }: { failure: string | undefined; onUnlocked: () => void }) {
  const { username } = useSuspenseQuery(meQuery).data
  const [confirming, setConfirming] = useState(false)
  return (
    <div className="flex flex-1 flex-col gap-4 pt-1">
      {failure !== undefined && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{codeMessage(failure)}</AlertDescription>
        </Alert>
      )}
      <PagePlaceholder
        icon={LockIcon}
        title={m.hidden_locked_title()}
        description={m.hidden_locked_description()}
        action={<Button onClick={() => setConfirming(true)}>{m.hidden_unlock()}</Button>}
      />
      <ConfirmIdentityDialog
        open={confirming}
        onOpenChange={setConfirming}
        username={username}
        reason={m.hidden_confirm_reason()}
        purpose="hidden"
        returnTo="/hidden"
        onConfirmed={onUnlocked}
      />
    </div>
  )
}

function Area({ entries, pages }: { entries: readonly HiddenAsset[]; pages: AssetPages & { isFetching: boolean } }) {
  const [reveal, setReveal] = useState<RevealRequest>()
  const shown = useLocation({ select: (location) => location.state.hiddenAsset })
  return (
    <MediaUrlsContext value={hiddenMediaUrls}>
      <RevealContext value={setReveal}>
        <div className="flex flex-1 flex-col gap-4 pt-1">
          {entries.length === 0 ? (
            <PagePlaceholder
              icon={EyeOffIcon}
              title={m.hidden_empty_title()}
              description={m.hidden_empty_description()}
            />
          ) : (
            <>
              <p className="max-w-3xl text-sm text-pretty text-muted-foreground">{m.hidden_note()}</p>
              <Grid entries={entries} pages={pages} reveal={reveal} />
            </>
          )}
        </div>
        {shown !== undefined && <Shown id={shown} entries={entries} pages={pages} />}
      </RevealContext>
    </MediaUrlsContext>
  )
}

const stateOf = ({ trash }: HiddenAsset) => {
  if (!trash) return undefined
  const left =
    trash.daysLeft === 0
      ? m.trash_due()
      : m.trash_days_left({ count: trash.daysLeft, shown: formatCount(trash.daysLeft) })
  return `${m.hidden_in_trash()} · ${left}`
}

function Grid({
  entries,
  pages,
  reveal,
}: {
  entries: readonly HiddenAsset[]
  pages: AssetPages
  reveal?: RevealRequest
}) {
  const { entries: actions, dialog } = useHiddenActions()
  const tiles = useMemo(() => entries.map(({ asset }) => asset), [entries])
  const byId = useMemo(() => new Map(entries.map((entry) => [entry.asset.id, entry])), [entries])
  const entriesOf = (ids: readonly string[]) => ids.flatMap((id) => byId.get(id) ?? [])
  const note = useCallback(
    (tile: TimelineAsset) => {
      const entry = byId.get(tile.id)
      return entry && stateOf(entry)
    },
    [byId],
  )
  return (
    <>
      <AssetGrid
        assets={tiles}
        open={{ hidden: true }}
        pages={pages}
        note={note}
        reveal={reveal}
        shortcuts={hiddenGridShortcuts}
        selectionBar={(ids, clear) => (
          <SelectionBar
            count={ids.length}
            onClear={clear}
            onKey={(event) => {
              if (runShortcut([blockedStarKeys(m.stars_hidden())], event)) event.preventDefault()
            }}
          >
            {actions(entriesOf(ids), clear).map((entry) => (
              <EntryButton key={entry.key} entry={entry} />
            ))}
          </SelectionBar>
        )}
        menu={(target, clear) => (
          <>
            <MenuShortcuts entries={blockedStarKeys(m.stars_hidden())} />
            <ContextMenuContent className={MENU_WIDTH}>
              {target.selection && target.ids.length > 1 && (
                <ContextMenuGroup>
                  <ContextMenuLabel>{m.selection_count({ shown: formatCount(target.ids.length) })}</ContextMenuLabel>
                </ContextMenuGroup>
              )}
              <MenuEntries
                kind="context"
                groups={[
                  actions(entriesOf(target.ids), () => {
                    if (target.selection) clear()
                  }),
                ]}
              />
            </ContextMenuContent>
          </>
        )}
      />
      {dialog}
    </>
  )
}

/** The viewer over the area, which goes on to the next photo once one has left it. */
function Shown({
  id,
  entries,
  pages: { hasNextPage, isFetchingNextPage, fetchNextPage, isFetching },
}: {
  id: string
  entries: readonly HiddenAsset[]
  pages: AssetPages & { isFetching: boolean }
}) {
  const navigate = useNavigate({ from: Route.fullPath })
  const router = useRouter()
  const { entries: actions, dialog } = useHiddenActions()
  const index = entries.findIndex(({ asset }) => asset.id === id)
  const entry = entries[index]
  const [previous, next] = [entries[index - 1]?.asset, entries[index + 1]?.asset]

  const atEnd = index === entries.length - 1
  useEffect(() => {
    if (atEnd && hasNextPage && !isFetchingNextPage) void fetchNextPage()
  }, [atEnd, hasNextPage, isFetchingNextPage, fetchNextPage])

  const show = (target: string | undefined) =>
    void navigate({ to: '/hidden', state: { hiddenAsset: target }, replace: true, resetScroll: false })
  // Shown again from elsewhere, or further down than what is loaded, as after a reload.
  const gone = entry === undefined && !isFetching
  useEffect(() => {
    if (gone) void navigate({ to: '/hidden', state: {}, replace: true, resetScroll: false })
  }, [gone, navigate])
  if (!entry) return dialog

  return (
    <>
      <HiddenViewer
        asset={entry.asset}
        state={stateOf(entry)}
        previous={previous}
        next={next}
        entries={actions([entry], () => show((next ?? previous)?.id))}
        onShow={show}
        onClose={() => backToGrid(router)}
      />
      {dialog}
    </>
  )
}
