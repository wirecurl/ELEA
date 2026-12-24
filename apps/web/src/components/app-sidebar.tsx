import { useQuery } from '@tanstack/react-query'
import { Link, type LinkProps, useMatchRoute } from '@tanstack/react-router'
import { cn } from 'cn'
import {
  ArchiveIcon,
  ArrowLeftIcon,
  ContactRoundIcon,
  CopyIcon,
  DatabaseBackupIcon,
  HardDriveIcon,
  HeartIcon,
  ImagesIcon,
  ImportIcon,
  InboxIcon,
  KeyRoundIcon,
  type LucideIcon,
  MapPinIcon,
  ScanFaceIcon,
  ScanSearchIcon,
  ScanTextIcon,
  SettingsIcon,
  ShieldCheckIcon,
  SquareLibraryIcon,
  Trash2Icon,
  UserPlusIcon,
  UsersIcon,
} from 'lucide-react'
import { useState } from 'react'

import { SidebarAlbums } from '@/components/albums/sidebar-albums'
import { useNewAlbum } from '@/components/albums/use-new-album'
import { EntryContextMenu } from '@/components/entry-menus'
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
  useSidebar,
} from '@/components/ui/sidebar'
import { useUploadPickers } from '@/components/upload/use-upload-pickers'
import { useEmptyTrash } from '@/components/use-empty-trash'
import { guestSummaryQuery } from '@/lib/api/endpoints'
import type { EntryGroups } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'

interface Destination {
  to: LinkProps['to']
  label: () => string
  icon: LucideIcon
  /** What can be done there without going there, in its context menu. */
  menu?: EntryGroups
  /** How much waits there for the user. */
  waiting?: number
}

interface DestinationGroup {
  label: () => string
  destinations: Destination[]
}

const LIBRARY: Destination[] = [
  { to: '/', label: m.nav_photos, icon: ImagesIcon },
  { to: '/albums', label: m.nav_albums, icon: SquareLibraryIcon },
  { to: '/people', label: m.nav_people, icon: ContactRoundIcon },
  { to: '/places', label: m.nav_places, icon: MapPinIcon },
  { to: '/favourites', label: m.nav_favourites, icon: HeartIcon },
  { to: '/archive', label: m.nav_archive, icon: ArchiveIcon },
  { to: '/duplicates', label: m.nav_duplicates, icon: CopyIcon },
  { to: '/guest-photos', label: m.nav_guests, icon: InboxIcon },
  { to: '/trash', label: m.nav_trash, icon: Trash2Icon },
]

const ADMIN: DestinationGroup[] = [
  {
    label: m.nav_admin_people,
    destinations: [
      { to: '/admin/users', label: m.nav_users, icon: UsersIcon },
      { to: '/admin/sign-in', label: m.nav_sign_in, icon: KeyRoundIcon },
      { to: '/admin/guests', label: m.nav_admin_guests, icon: UserPlusIcon },
    ],
  },
  {
    label: m.nav_admin_data,
    destinations: [
      { to: '/admin/storage', label: m.nav_storage, icon: HardDriveIcon },
      { to: '/admin/backups', label: m.nav_backups, icon: DatabaseBackupIcon },
      { to: '/admin/trash', label: m.nav_trash, icon: Trash2Icon },
      { to: '/admin/integrity', label: m.nav_integrity, icon: ShieldCheckIcon },
      { to: '/admin/immich', label: m.nav_immich, icon: ImportIcon },
      { to: '/admin/smart-search', label: m.nav_smart_search, icon: ScanSearchIcon },
      { to: '/admin/text-recognition', label: m.nav_text_recognition, icon: ScanTextIcon },
      { to: '/admin/faces', label: m.nav_faces, icon: ScanFaceIcon },
    ],
  },
]

function NavItem({ to, label, icon: Icon, menu = [], waiting = 0 }: Destination) {
  const { isMobile, setOpenMobile } = useSidebar()
  const matchRoute = useMatchRoute()
  const text = label()
  return (
    <EntryContextMenu groups={menu} render={<SidebarMenuItem />}>
      <SidebarMenuButton
        isActive={Boolean(matchRoute({ to, fuzzy: to !== '/' }))}
        tooltip={text}
        render={<Link to={to} onClick={() => isMobile && setOpenMobile(false)} />}
      >
        <Icon />
        <span>{text}</span>
        {waiting > 0 && <span className="sr-only">{m.nav_waiting({ shown: formatCount(waiting) })}</span>}
      </SidebarMenuButton>
      {waiting > 0 && <SidebarMenuBadge aria-hidden>{formatCount(waiting)}</SidebarMenuBadge>}
    </EntryContextMenu>
  )
}

function NavGroup({ label, destinations }: DestinationGroup) {
  return (
    <SidebarGroup>
      <SidebarGroupLabel>{label()}</SidebarGroupLabel>
      <SidebarGroupContent>
        <SidebarMenu>
          {destinations.map((destination) => (
            <NavItem key={destination.to} {...destination} />
          ))}
        </SidebarMenu>
      </SidebarGroupContent>
    </SidebarGroup>
  )
}

function LibraryNavigation({ isAdmin }: { isAdmin: boolean }) {
  const { isMobile, setOpenMobile } = useSidebar()
  const pickers = useUploadPickers()
  const newAlbum = useNewAlbum(() => isMobile && setOpenMobile(false))
  const emptying = useEmptyTrash()
  const menus: Partial<Record<string, EntryGroups>> = {
    '/': [pickers.entries],
    '/albums': [[newAlbum.byHand, newAlbum.smart]],
    '/trash': [[emptying.entry]],
  }
  const guests = useQuery(guestSummaryQuery).data
  // Most households never let guests add anything.
  const hasGuests = guests !== undefined && (guests.enabled || guests.waiting + guests.refused > 0)
  const destinations = LIBRARY.filter(({ to }) => to !== '/guest-photos' || hasGuests).map((destination) => ({
    ...destination,
    menu: menus[destination.to ?? ''],
    waiting: destination.to === '/guest-photos' ? guests?.waiting : undefined,
  }))
  return (
    <>
      <SidebarHeader>
        <div className="flex h-12 items-center gap-3 px-1 group-data-[collapsible=icon]:px-0">
          <span
            aria-hidden
            className="flex size-9 shrink-0 items-center justify-center rounded-xl bg-primary font-semibold text-primary-foreground"
          >
            {PRODUCT_NAME.slice(0, 1)}
          </span>
          <span className="truncate text-headline group-data-[collapsible=icon]:hidden">{PRODUCT_NAME}</span>
        </div>
      </SidebarHeader>
      <SidebarContent>
        <SidebarGroup className="py-0">
          <SidebarGroupContent>
            <SidebarMenu aria-label={m.nav_library()}>
              {destinations.map((destination) => (
                <NavItem key={destination.to} {...destination} />
              ))}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
        <SidebarAlbums />
      </SidebarContent>
      {isAdmin && (
        <SidebarFooter>
          <SidebarMenu>
            <NavItem to="/admin" label={m.nav_admin} icon={SettingsIcon} />
          </SidebarMenu>
        </SidebarFooter>
      )}
      {pickers.inputs}
      {newAlbum.dialogs}
      {emptying.dialog}
    </>
  )
}

function AdminNavigation() {
  return (
    <>
      <SidebarHeader>
        <SidebarMenu className="h-12 justify-center">
          <NavItem to="/" label={m.nav_back_to_library} icon={ArrowLeftIcon} />
        </SidebarMenu>
        <p className="truncate px-2 text-headline group-data-[collapsible=icon]:hidden">{m.nav_admin()}</p>
      </SidebarHeader>
      <SidebarContent>
        {ADMIN.map((group) => (
          <NavGroup key={group.label()} {...group} />
        ))}
      </SidebarContent>
    </>
  )
}

/** The library's navigation, or inside `/admin` the administration's, which replaces it. */
export function AppSidebar({ isAdmin }: { isAdmin: boolean }) {
  const matchRoute = useMatchRoute()
  const view = matchRoute({ to: '/admin', fuzzy: true }) ? 'admin' : 'library'
  // Only a switch between the two slides in; the first page of a visit shows the sidebar as it is.
  const [shown, setShown] = useState({ view, switched: false })
  if (shown.view !== view) setShown({ view, switched: true })

  return (
    <Sidebar collapsible="icon" className="group-data-[side=left]:border-r-0">
      <div
        key={view}
        className={cn(
          'flex min-h-0 flex-1 flex-col',
          shown.switched && 'ease-standard motion-safe:animate-in motion-safe:fade-in-0',
          shown.switched &&
            (view === 'admin' ? 'motion-safe:slide-in-from-right-4' : 'motion-safe:slide-in-from-left-4'),
        )}
      >
        {view === 'admin' ? <AdminNavigation /> : <LibraryNavigation isAdmin={isAdmin} />}
      </div>
      <SidebarRail className="outline-none" />
    </Sidebar>
  )
}
