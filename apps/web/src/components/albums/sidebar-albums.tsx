import { Link, useMatchRoute, useNavigate } from '@tanstack/react-router'
import { cn } from 'cn'
import { ChevronRightIcon, type LucideIcon, RotateCwIcon, SquareLibraryIcon, UsersIcon, ZapIcon } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'

import { AlbumContextMenu } from '@/components/albums/album-context-menu'
import { useAlbumActions } from '@/components/albums/use-album-actions'
import { useAlbumDrop } from '@/components/albums/use-album-drop'
import { useNewAlbum } from '@/components/albums/use-new-album'
import { EntryContextMenu } from '@/components/entry-menus'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { ScrollArea } from '@/components/ui/scroll-area'
import {
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarMenuSkeleton,
  useSidebar,
} from '@/components/ui/sidebar'
import { Skeleton } from '@/components/ui/skeleton'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useAlbums } from '@/hooks/use-albums'
import { useAlbumsOrder } from '@/hooks/use-orders'
import { coverUrl, sharedLine, sortedAlbums } from '@/lib/albums'
import type { Album } from '@/lib/api/schema.gen'
import { loadAlbumsShown, saveAlbumsShown } from '@/lib/sidebar-albums'
import { m } from '@/paraglide/messages'

/**
 * The user's albums in the order of the albums page. The list scrolls by itself in the room the rest of the sidebar
 * leaves, and folds away; the sidebar collapsed to icons leaves it out, as the library's albums entry leads to them.
 */
export function SidebarAlbums() {
  const { isMobile, setOpenMobile } = useSidebar()
  const [shown, setShown] = useState(loadAlbumsShown)
  const onNavigate = () => isMobile && setOpenMobile(false)
  const newAlbum = useNewAlbum(onNavigate)

  return (
    <Collapsible
      open={shown}
      onOpenChange={(open) => {
        setShown(open)
        saveAlbumsShown(open)
      }}
      // A window too low for some albums below the navigation scrolls both instead.
      className={cn('flex flex-col group-data-[collapsible=icon]:hidden', shown && 'min-h-48 flex-1')}
    >
      <SidebarGroup className="min-h-0 flex-1">
        <EntryContextMenu
          groups={[[newAlbum.byHand, newAlbum.smart]]}
          render={
            <SidebarGroupLabel
              render={<CollapsibleTrigger />}
              className="w-full shrink-0 text-left hover:bg-sidebar-accent hover:text-sidebar-accent-foreground"
            />
          }
        >
          {m.nav_albums()}
          <ChevronRightIcon className="ms-auto transition-transform in-data-panel-open:rotate-90" />
        </EntryContextMenu>
        <SidebarGroupContent className="flex min-h-0 flex-1 flex-col">
          <CollapsibleContent className="flex min-h-0 flex-1 flex-col">
            {/* As wide as the sidebar, so that nothing cuts off the rings around an album. */}
            <ScrollArea className="-mx-2 min-h-0 flex-1 [&>[data-slot=scroll-area-viewport]]:overscroll-contain">
              <div className="px-2 pb-0.5">
                <AlbumList onNavigate={onNavigate} />
              </div>
            </ScrollArea>
          </CollapsibleContent>
        </SidebarGroupContent>
      </SidebarGroup>
      {newAlbum.dialogs}
    </Collapsible>
  )
}

function AlbumList({ onNavigate }: { onNavigate: () => void }) {
  const albums = useAlbums()
  const [order] = useAlbumsOrder()

  // Albums already shown stay while a later refresh fails; the next change refreshes them again.
  if (albums.data) {
    return (
      <SidebarMenu className="mt-0.5">
        {sortedAlbums(albums.data, order).map((album) => (
          <AlbumItem key={album.id} album={album} onNavigate={onNavigate} />
        ))}
      </SidebarMenu>
    )
  }
  if (albums.isError) {
    return (
      <div className="flex flex-col gap-0.5 pt-1">
        <p className="px-3 py-1 text-xs text-sidebar-foreground/70">{m.nav_albums_failed()}</p>
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton size="sm" onClick={() => void albums.refetch()}>
              <RotateCwIcon />
              <span>{m.error_retry()}</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </div>
    )
  }
  return (
    <div role="status" aria-label={m.ui_loading()} className="flex flex-col gap-0.5 pt-0.5">
      {[0, 1, 2].map((index) => (
        <SidebarMenuSkeleton key={index} showIcon className="h-9" />
      ))}
    </div>
  )
}

function AlbumItem({ album, onNavigate }: { album: Album; onNavigate: () => void }) {
  const matchRoute = useMatchRoute()
  const navigate = useNavigate()
  const open = Boolean(matchRoute({ to: '/albums/$albumId', params: { albumId: album.id }, fuzzy: true }))
  const actions = useAlbumActions(album, () => {
    if (open) void navigate({ to: '/albums' })
  })
  const drop = useAlbumDrop(album)
  const cover = coverUrl(album)
  const shared = sharedLine(album)
  const marks = Number(album.smart) + Number(shared !== undefined)
  const link = useRef<HTMLAnchorElement>(null)
  useEffect(() => {
    if (open) link.current?.scrollIntoView({ block: 'nearest' })
  }, [open])
  return (
    <>
      <AlbumContextMenu actions={actions} render={<SidebarMenuItem {...drop.handlers} />}>
        <SidebarMenuButton
          isActive={open}
          className={cn(
            'px-2',
            // As wide as the marks over its end.
            marks === 1 && 'pe-9',
            marks === 2 && 'pe-16',
            drop.over && 'bg-sidebar-accent ring-2 ring-sidebar-ring',
          )}
          render={<Link ref={link} to="/albums/$albumId" params={{ albumId: album.id }} onClick={onNavigate} />}
        >
          {cover !== undefined ? (
            <img
              src={cover}
              alt=""
              loading="lazy"
              decoding="async"
              draggable={false}
              className="size-6 shrink-0 rounded-sm bg-sidebar-accent object-cover"
            />
          ) : !album.counted ? (
            <Skeleton className="size-6 shrink-0 rounded-sm bg-sidebar-accent" />
          ) : (
            <span className="flex size-6 shrink-0 items-center justify-center rounded-sm bg-sidebar-accent text-sidebar-foreground/70">
              <SquareLibraryIcon aria-hidden />
            </span>
          )}
          <span className="truncate">{album.name}</span>
        </SidebarMenuButton>
        <span className="absolute inset-y-0 right-1 flex items-center text-sidebar-foreground/50">
          {album.smart && (
            <AlbumMark
              label={m.smart_album()}
              icon={ZapIcon}
              onOpen={actions.smart ? actions.editCriteria : undefined}
            />
          )}
          {shared !== undefined && <AlbumMark label={shared} icon={UsersIcon} onOpen={actions.showMembers} />}
        </span>
      </AlbumContextMenu>
      {actions.dialogs}
    </>
  )
}

/** What an album is, small at the end of its row; `onOpen` leads to where the user changes that. */
function AlbumMark({ label, icon: Icon, onOpen }: { label: string; icon: LucideIcon; onOpen?: () => void }) {
  if (!onOpen) {
    return (
      <span className="pointer-events-none flex size-7 items-center justify-center">
        <Icon role="img" aria-label={label} className="size-3.5" />
      </span>
    )
  }
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <button
            type="button"
            aria-label={label}
            aria-haspopup="dialog"
            onClick={onOpen}
            className="flex size-7 items-center justify-center rounded-xl ring-sidebar-ring outline-hidden hover:text-sidebar-accent-foreground focus-visible:ring-2"
          />
        }
      >
        <Icon aria-hidden className="size-3.5" />
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}
