import { useInfiniteQuery } from '@tanstack/react-query'
import { createFileRoute, Link, Outlet, useNavigate } from '@tanstack/react-router'
import {
  ChevronLeftIcon,
  DownloadIcon,
  ImageMinusIcon,
  ImagesIcon,
  Link2Icon,
  MaximizeIcon,
  PlayIcon,
  SquareLibraryIcon,
  TriangleAlertIcon,
  ZapIcon,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'

import { AlbumContextMenu } from '@/components/albums/album-context-menu'
import { AlbumLinkCount } from '@/components/albums/album-link-count'
import { AlbumMenu } from '@/components/albums/album-menu'
import { EditSmartAlbumDialog } from '@/components/albums/smart-album-dialog'
import { useAlbumActions } from '@/components/albums/use-album-actions'
import { useAlbumCover } from '@/components/albums/use-album-cover'
import { useComparison } from '@/components/comparison/use-comparison'
import { AssetGrid, type AssetPages } from '@/components/grid/asset-grid'
import { IconButton, IconLink } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { MediaUrlsContext } from '@/components/media-urls'
import { MenuShortcuts } from '@/components/grid/menu-keys'
import { blockedStarKeys } from '@/components/labels/use-star-keys'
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
import { FileDropZone } from '@/components/upload/drop-zone'
import { useAlbums } from '@/hooks/use-albums'
import { useAlbumOrder } from '@/hooks/use-orders'
import { canAddTo, countLine, itemMediaUrls, pictureOf, sharedLine } from '@/lib/albums'
import { isApiError } from '@/lib/api/client'
import { albumItemsQuery, albumOriginalUrl } from '@/lib/api/endpoints'
import type { Album, AlbumItem, AssetSummary } from '@/lib/api/schema.gen'
import { itemTileOf } from '@/lib/assets'
import { useAlbumUndo } from '@/lib/commands/use-album-undo'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { type ActionEntry, type EntryGroups, runShortcut } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { savingOf } from '@/lib/made-download'
import { m } from '@/paraglide/messages'

/** An album's photos and videos, which stay in place under the viewer. */
export const Route = createFileRoute('/_app/albums/$albumId')({
  staticData: { title: m.nav_albums },
  component: AlbumPage,
})

function AlbumPage() {
  const { albumId } = Route.useParams()
  const navigate = useNavigate()
  const albums = useAlbums()
  const [order] = useAlbumOrder(albumId)
  const pages = useInfiniteQuery(albumItemsQuery(albumId, order))
  const items = useMemo(() => pages.data?.pages.flatMap((page) => page.items), [pages.data])
  const urls = useMemo(() => itemMediaUrls(albumId, items ?? []), [albumId, items])
  const [reveal, setReveal] = useState<RevealRequest>()
  const album = albums.data?.find((entry) => entry.id === albumId)
  const gone = (albums.data !== undefined && !albums.isError && !album) || isApiError(pages.error, 'album_not_found')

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
    content = <AlbumGrid album={album} items={items} pages={pages} reveal={reveal} />
  }

  return (
    <RevealContext value={setReveal}>
      <div className="flex flex-1 flex-col gap-4 pt-1">
        <div className="flex items-center gap-2 max-sm:items-start">
          <IconLink label={m.album_back()} render={<Link to="/albums" />}>
            <ChevronLeftIcon />
          </IconLink>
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
      <AlbumContextMenu
        actions={actions}
        opened
        // The line below the name is as wide as the page on phones, where the icons leave the name little room.
        render={<div className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2" />}
      >
        <h2 className="line-clamp-2 text-headline break-words sm:line-clamp-1">{album.name}</h2>
        <div className="flex flex-wrap items-center gap-x-1.5 text-sm text-muted-foreground max-sm:col-span-2 sm:col-start-1">
          <p>
            {album.smart && (
              <ZapIcon role="img" aria-label={m.smart_album()} className="me-1.5 inline size-3.5 align-[-0.125em]" />
            )}
            {[countLine(album), sharedLine(album)].filter(Boolean).join(' · ')}
          </p>
          {actions.owned && <AlbumLinkCount album={album} onOpen={actions.shareLink} />}
        </div>
        <div className="col-start-2 row-start-1 flex items-center sm:row-end-3 sm:gap-1">
          {actions.showSlides && (
            <IconButton label={m.slideshow()} onClick={actions.showSlides}>
              <PlayIcon />
            </IconButton>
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
          {actions.owned && (
            <IconButton label={m.album_share()} onClick={actions.shareLink}>
              <Link2Icon />
            </IconButton>
          )}
          <AlbumMenu actions={actions} opened />
        </div>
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
        <Button size="sm" onClick={() => setEditing(true)}>
          <ZapIcon data-icon="inline-start" />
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
  pages,
  reveal,
}: {
  album: Album
  items: readonly AlbumItem[]
  pages: AssetPages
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
        pages={pages}
        reveal={reveal}
        selectionBar={(ids, clear) => {
          const picked = itemsOf(ids)
          const own = summariesOf(picked)
          const removals = album.smart ? [] : [{ ...removalOf(ids, clear), blocked: removalBlock(picked) }]
          return own.length < picked.length ? (
            <SharedSelectionBar items={picked} slideshow={play(ids)} removals={removals} onClear={clear} />
          ) : (
            <GridSelectionBar assets={own} place={open} onClear={clear} here={removals} />
          )
        }}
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
                    ...savingOf(pictureOf(only).kind, albumOriginalUrl(album.id, target.id)),
                  },
                ]
              : []
          return (
            <SharedMenu
              items={picked}
              groups={[
                [{ key: 'open', label: m.menu_open(), icon: MaximizeIcon, run: onOpen }, play(target.ids)],
                [...here, ...downloads],
              ]}
            />
          )
        }}
      />
    </>
  )
}

/** What an album's entries are compared by: that of the library, or the little the album tells of somebody else's. */
const comparableOf = ({ asset }: AlbumItem) =>
  asset.source === 'library' ? asset : { ...asset.picture, picture: asset.picture }

/** The selection bar for entries not all of which are in the user's library: they can only be taken out of the album. */
function SharedSelectionBar({
  items,
  slideshow,
  removals,
  onClear,
}: {
  items: readonly AlbumItem[]
  slideshow: ActionEntry
  removals: readonly ActionEntry[]
  onClear: () => void
}) {
  const { entry, look } = useComparison(items.map(comparableOf))
  return (
    <SelectionBar
      count={items.length}
      onClear={onClear}
      onKey={(event) => {
        if (runShortcut([[slideshow, entry], blockedStarKeys(m.stars_not_own())], event)) event.preventDefault()
      }}
    >
      {[slideshow, ...look, ...removals].map((button) => (
        <EntryButton key={button.key} entry={button} />
      ))}
    </SelectionBar>
  )
}

/** The menu of such entries. */
function SharedMenu({ items, groups }: { items: readonly AlbumItem[]; groups: EntryGroups }) {
  const { entry, look } = useComparison(items.map(comparableOf))
  return (
    <>
      <MenuShortcuts entries={[...blockedStarKeys(m.stars_not_own()), entry]} />
      <ContextMenuContent className={MENU_WIDTH}>
        <MenuEntries kind="context" groups={[...groups, look]} />
      </ContextMenuContent>
    </>
  )
}

/** The assets among an album's entries that are in the user's library. */
const summariesOf = (items: readonly AlbumItem[]): AssetSummary[] =>
  items.flatMap(({ asset }) => (asset.source === 'library' ? [asset] : []))
