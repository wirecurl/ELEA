import { useQuery } from '@tanstack/react-query'
import { Link, useMatchRoute } from '@tanstack/react-router'
import { ChevronRightIcon, RotateCwIcon, SquareLibraryIcon } from 'lucide-react'
import { useState } from 'react'

import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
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
import { albumsQuery, thumbnailUrl } from '@/lib/api/endpoints'
import type { Album } from '@/lib/api/schema.gen'
import { loadAlbumsShown, saveAlbumsShown } from '@/lib/sidebar-albums'
import { m } from '@/paraglide/messages'

/**
 * The user's albums in the order of the albums page, below the way to that page. The list folds away, and the
 * sidebar collapsed to icons keeps only the way to the albums page.
 */
export function SidebarAlbums() {
  const { isMobile, state, setOpenMobile } = useSidebar()
  const matchRoute = useMatchRoute()
  const [shown, setShown] = useState(loadAlbumsShown)
  const onNavigate = () => isMobile && setOpenMobile(false)
  const iconsOnly = state === 'collapsed' && !isMobile
  const allAlbums = m.nav_all_albums()

  return (
    <Collapsible
      open={shown}
      onOpenChange={(open) => {
        setShown(open)
        saveAlbumsShown(open)
      }}
    >
      <SidebarGroup>
        <SidebarGroupLabel
          render={<CollapsibleTrigger />}
          className="w-full text-left group-data-[collapsible=icon]:invisible hover:bg-sidebar-accent hover:text-sidebar-accent-foreground"
        >
          {m.nav_albums()}
          <ChevronRightIcon className="ms-auto transition-transform in-data-panel-open:rotate-90" />
        </SidebarGroupLabel>
        <SidebarGroupContent>
          <SidebarMenu>
            <SidebarMenuItem>
              <SidebarMenuButton
                // Collapsed to icons the albums are not listed, so this stands for whichever one is open.
                isActive={Boolean(matchRoute({ to: '/albums', fuzzy: iconsOnly }))}
                tooltip={allAlbums}
                render={<Link to="/albums" activeOptions={{ exact: !iconsOnly }} onClick={onNavigate} />}
              >
                <SquareLibraryIcon />
                <span>{allAlbums}</span>
              </SidebarMenuButton>
            </SidebarMenuItem>
          </SidebarMenu>
          <CollapsibleContent className="group-data-[collapsible=icon]:hidden">
            <AlbumList onNavigate={onNavigate} />
          </CollapsibleContent>
        </SidebarGroupContent>
      </SidebarGroup>
    </Collapsible>
  )
}

function AlbumList({ onNavigate }: { onNavigate: () => void }) {
  const albums = useQuery(albumsQuery)

  // Albums already shown stay while a later refresh fails; the next change refreshes them again.
  if (albums.data) {
    return (
      <SidebarMenu className="mt-0.5">
        {albums.data.map((album) => (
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
  return (
    <SidebarMenuItem>
      <SidebarMenuButton
        isActive={Boolean(matchRoute({ to: '/albums/$albumId', params: { albumId: album.id }, fuzzy: true }))}
        className="px-2"
        render={<Link to="/albums/$albumId" params={{ albumId: album.id }} onClick={onNavigate} />}
      >
        {album.coverAssetId ? (
          <img
            src={thumbnailUrl(album.coverAssetId)}
            alt=""
            loading="lazy"
            decoding="async"
            draggable={false}
            className="size-6 shrink-0 rounded-sm bg-sidebar-accent object-cover"
          />
        ) : (
          <span className="flex size-6 shrink-0 items-center justify-center rounded-sm bg-sidebar-accent text-sidebar-foreground/70">
            <SquareLibraryIcon aria-hidden />
          </span>
        )}
        <span>{album.name}</span>
      </SidebarMenuButton>
    </SidebarMenuItem>
  )
}
