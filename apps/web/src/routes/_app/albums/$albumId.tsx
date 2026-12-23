import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { createFileRoute, Link, Outlet, useNavigate } from '@tanstack/react-router'
import {
  ChevronLeftIcon,
  DownloadIcon,
  FunnelIcon,
  ImageMinusIcon,
  ImagesIcon,
  Link2Icon,
  MaximizeIcon,
  SquareLibraryIcon,
  TriangleAlertIcon,
  UsersIcon,
} from 'lucide-react'
import { useCallback, useMemo, useState } from 'react'
import { toast } from 'sonner'

import { AlbumContextMenu } from '@/components/albums/album-context-menu'
import { AlbumMenu } from '@/components/albums/album-menu'
import { EditSmartAlbumDialog } from '@/components/albums/smart-album-dialog'
import { useAlbumActions } from '@/components/albums/use-album-actions'
import { useAlbumCover } from '@/components/albums/use-album-cover'
import { AssetGrid } from '@/components/grid/asset-grid'
import { LoadError } from '@/components/load-error'
import { MediaUrlsContext } from '@/components/media-urls'
import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { PagePlaceholder } from '@/components/page-placeholder'
import { AssetMenu } from '@/components/selection/asset-menu'
import { EntryButton } from '@/components/selection/entry-buttons'
import { GridSelectionBar } from '@/components/selection/grid-selection-bar'
import { SelectionBar } from '@/components/selection/selection-bar'
import { slideshowEntry } from '@/components/selection/use-asset-entries'
import { useSlideshow } from '@/components/slideshow/use-slideshow'
import { SortMenu } from '@/components/sort-menu'
import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { tileLink } from '@/components/timeline/tile-link'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { ContextMenuContent } from '@/components/ui/context-menu'
import { Skeleton } from '@/components/ui/skeleton'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { FileDropZone } from '@/components/upload/drop-zone'
import { useAlbumOrder } from '@/hooks/use-orders'
import { canAddTo, itemMediaUrls, pictureOf, sharedLine } from '@/lib/albums'
import { isApiError } from '@/lib/api/client'
import { albumItemsQuery, albumOriginalUrl, albumsQuery } from '@/lib/api/endpoints'
import type { Album, AlbumItem, AssetSummary } from '@/lib/api/schema.gen'
import { itemTileOf } from '@/lib/assets'
import { useAlbumUndo } from '@/lib/commands/use-album-undo'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { type ActionEntry, runShortcut } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** An album's photos and videos, which stay in place under the viewer. */
export const Route = createFileRoute('/_app/albums/$albumId')({
  staticData: { title: m.nav_albums },
  component: AlbumPage,
})

function AlbumPage() {
  const { albumId } = Route.useParams()
  const navigate = useNavigate()
  const albums = useQuery(albumsQuery)
  const [order] = useAlbumOrder(albumId)
  const pages = useInfiniteQuery(albumItemsQuery(albumId, order))
  const items = useMemo(() => pages.data?.pages.flatMap((page) => page.items), [pages.data])
  const urls = useMemo(() => itemMediaUrls(albumId, items ?? []), [albumId, items])
  const [reveal, setReveal] = useState<RevealRequest>()
  const album = albums.data?.find((entry) => entry.id === albumId)
  const gone = (albums.isSuccess && !album) || isApiError(pages.error, 'album_not_found')

  let content
  if (gone) {
    content = (
      <PagePlaceholder
        icon={SquareLibraryIcon}
        title={m.album_not_found_title()}
        description={m.album_not_found_description()}
      />
    )
  } else if (albums.isError || pages.isError) {
    const failed = albums.isError ? albums : pages
    content = <LoadError error={failed.error} onRetry={() => void failed.refetch()} />
  } else if (!album || !items) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-48" />
  } else if (items.length === 0) {
    content = (
      <PagePlaceholder
        icon={ImagesIcon}
        title={album.smart ? m.smart_empty_title() : m.album_empty_title()}
        description={emptyDescription(album)}
      />
    )
  } else {
    content = (
      <AlbumGrid
        album={album}
        items={items}
        hasMore={pages.hasNextPage}
        loadingMore={pages.isFetchingNextPage}
        onMore={pages.fetchNextPage}
        reveal={reveal}
      />
    )
  }

  return (
    <RevealContext value={setReveal}>
      <div className="flex flex-1 flex-col gap-4 pt-1">
        <div className="flex items-center gap-2">
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={m.album_back()}
                  nativeButton={false}
                  render={<Link to="/albums" />}
                />
              }
            >
              <ChevronLeftIcon />
            </TooltipTrigger>
            <TooltipContent>{m.album_back()}</TooltipContent>
          </Tooltip>
          {album && <AlbumHeading album={album} onGone={() => void navigate({ to: '/albums' })} />}
        </div>
        {album?.criteriaGone && <CriteriaGone album={album} />}
        <MediaUrlsContext value={urls}>{content}</MediaUrlsContext>
      </div>
      {album && <FileDropZone album={canAddTo(album) ? album : undefined} />}
      <Outlet />
    </RevealContext>
  )
}

function emptyDescription(album: Album): string {
  if (album.smart) return album.role === 'owner' ? m.smart_empty_description() : m.smart_empty_shared()
  return canAddTo(album) ? m.album_empty_description() : m.album_empty_shared()
}

function AlbumHeading({ album, onGone }: { album: Album; onGone: () => void }) {
  const actions = useAlbumActions(album, onGone)
  const [order, setOrder] = useAlbumOrder(album.id)
  return (
    <>
      <AlbumContextMenu actions={actions} opened render={<div className="flex min-w-0 flex-1 items-center gap-2" />}>
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-headline">{album.name}</h2>
          <p className="text-sm text-muted-foreground">
            {album.smart && (
              <FunnelIcon role="img" aria-label={m.smart_album()} className="me-1.5 inline size-3.5 align-[-0.125em]" />
            )}
            {[m.timeline_count({ count: album.assetCount, shown: formatCount(album.assetCount) }), sharedLine(album)]
              .filter(Boolean)
              .join(' · ')}
          </p>
        </div>
        <Button variant="outline" onClick={actions.showMembers}>
          <UsersIcon data-icon="inline-start" />
          <span className="max-sm:sr-only">{actions.owned ? m.album_members() : m.album_members_show()}</span>
        </Button>
        {actions.owned && (
          <Button variant="outline" onClick={actions.shareLink}>
            <Link2Icon data-icon="inline-start" />
            <span className="max-sm:sr-only">{m.album_share()}</span>
          </Button>
        )}
        {album.assetCount > 1 && (
          <SortMenu
            items={[
              { value: 'oldest', label: m.sort_oldest() },
              { value: 'newest', label: m.sort_newest() },
              { value: 'added', label: m.sort_added() },
            ]}
            value={order}
            onChange={setOrder}
          />
        )}
        <AlbumMenu actions={actions} opened />
      </AlbumContextMenu>
      {actions.dialogs}
    </>
  )
}

/** Tells the owner that the album looks for something gone, and lets them put it right. */
function CriteriaGone({ album }: { album: Album }) {
  const [editing, setEditing] = useState(false)
  return (
    <Alert>
      <TriangleAlertIcon />
      <AlertTitle>{m.smart_gone_title()}</AlertTitle>
      <AlertDescription className="flex flex-col items-start gap-3">
        {m.smart_gone()}
        <Button variant="outline" size="sm" onClick={() => setEditing(true)}>
          <FunnelIcon data-icon="inline-start" />
          {m.smart_edit()}
        </Button>
      </AlertDescription>
      <EditSmartAlbumDialog album={album} open={editing} onOpenChange={setEditing} />
    </Alert>
  )
}

function AlbumGrid({
  album,
  items,
  hasMore,
  loadingMore,
  onMore,
  reveal,
}: {
  album: Album
  items: readonly AlbumItem[]
  hasMore: boolean
  loadingMore: boolean
  onMore: () => Promise<unknown>
  reveal?: RevealRequest
}) {
  const command = useBatchedCommand()
  const undo = useAlbumUndo()
  const navigate = useNavigate()
  const tiles = useMemo(() => items.map(itemTileOf), [items])
  const byId = useMemo(() => new Map(items.map((item) => [pictureOf(item).id, item])), [items])
  const itemsOf = (ids: readonly string[]) =>
    ids.flatMap((id) => {
      const item = byId.get(id)
      return item ? [item] : []
    })
  const more = useCallback(() => {
    if (!loadingMore) void onMore()
  }, [loadingMore, onMore])
  const remove = async (ids: readonly string[], onRemoved: () => void) => {
    const { done, answers, failed } = await command.send(ids, (assetIds) => ({
      type: 'removeFromAlbum',
      albumId: album.id,
      assetIds,
    }))
    if (done.length > 0) {
      toast.success(m.album_removed({ count: done.length, shown: formatCount(done.length) }), { action: undo(answers) })
    }
    if (failed.length === 0) onRemoved()
  }
  const removalOf = (ids: readonly string[], onRemoved: () => void): ActionEntry => ({
    key: 'remove-from-album',
    label: m.album_remove(),
    icon: ImageMinusIcon,
    run: () => void remove(ids, onRemoved),
  })
  const coverOf = useAlbumCover(album)
  const open = { albumId: album.id }
  const slideshow = useSlideshow(open)
  const play = (ids: readonly string[]) =>
    slideshowEntry(() => slideshow.start(ids.length > 1 ? { only: ids } : { from: ids[0] }))
  const removalBlock = (picked: readonly AlbumItem[]) =>
    picked.every((item) => item.canRemove) ? undefined : m.error_album_entry_forbidden()

  return (
    <>
      {slideshow.dialog}
      <AssetGrid
        assets={tiles}
        open={open}
        hasMore={hasMore}
        onMore={more}
        reveal={reveal}
        selectionBar={
          items.some((item) => item.canRemove || item.asset.source === 'library')
            ? (ids, clear) => {
                const picked = itemsOf(ids)
                const own = summariesOf(picked)
                const removals = album.smart ? [] : [{ ...removalOf(ids, clear), blocked: removalBlock(picked) }]
                // What is not in the user's library can only be taken out of the album.
                return own.length < picked.length ? (
                  <SelectionBar
                    count={picked.length}
                    onClear={clear}
                    onKey={(event) => {
                      if (runShortcut([[play(ids)]], event)) event.preventDefault()
                    }}
                  >
                    <EntryButton entry={play(ids)} />
                    {removals.map((removal) => (
                      <EntryButton key={removal.key} entry={removal} />
                    ))}
                  </SelectionBar>
                ) : (
                  <GridSelectionBar assets={own} place={open} onClear={clear} here={removals} />
                )
              }
            : undefined
        }
        draggable={(id) => byId.get(id)?.asset.source === 'library'}
        menu={(target, clear) => {
          const picked = itemsOf(target.ids)
          const own = summariesOf(picked)
          const [only] = picked
          const onOpen = () => void navigate(tileLink(open, target.id))
          const removals =
            !album.smart && removalBlock(picked) === undefined
              ? [
                  removalOf(target.ids, () => {
                    if (target.selection) clear()
                  }),
                ]
              : []
          const here = [...(target.ids.length === 1 ? coverOf(target.id) : []), ...removals]
          if (own.length === picked.length)
            return <AssetMenu target={target} assets={own} place={open} onOpen={onOpen} onClear={clear} here={here} />
          const downloads =
            picked.length === 1 && only?.asset.source === 'album' && only.asset.canDownload
              ? [
                  {
                    key: 'download',
                    label: m.viewer_download_menu(),
                    icon: DownloadIcon,
                    href: albumOriginalUrl(album.id, target.id),
                  },
                ]
              : []
          return (
            <ContextMenuContent className={MENU_WIDTH}>
              <MenuEntries
                kind="context"
                groups={[
                  [{ key: 'open', label: m.menu_open(), icon: MaximizeIcon, run: onOpen }, play(target.ids)],
                  [...here, ...downloads],
                ]}
              />
            </ContextMenuContent>
          )
        }}
      />
    </>
  )
}

/** The assets among an album's entries that are in the user's library. */
const summariesOf = (items: readonly AlbumItem[]): AssetSummary[] =>
  items.flatMap(({ asset }) => (asset.source === 'library' ? [asset] : []))
