import { Link, type LinkProps, useMatchRoute } from '@tanstack/react-router'
import {
  ArchiveIcon,
  CopyIcon,
  DatabaseBackupIcon,
  HeartIcon,
  ImagesIcon,
  ImportIcon,
  KeyRoundIcon,
  type LucideIcon,
  MapPinIcon,
  ShieldCheckIcon,
  SquareLibraryIcon,
  Trash2Icon,
  UsersIcon,
} from 'lucide-react'

import {
  Sidebar,
  SidebarContent,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
  useSidebar,
} from '@/components/ui/sidebar'
import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'

interface Destination {
  to: LinkProps['to']
  label: () => string
  icon: LucideIcon
}

const LIBRARY: Destination[] = [
  { to: '/', label: m.nav_photos, icon: ImagesIcon },
  { to: '/albums', label: m.nav_albums, icon: SquareLibraryIcon },
  { to: '/places', label: m.nav_places, icon: MapPinIcon },
  { to: '/favourites', label: m.nav_favourites, icon: HeartIcon },
  { to: '/archive', label: m.nav_archive, icon: ArchiveIcon },
  { to: '/duplicates', label: m.nav_duplicates, icon: CopyIcon },
  { to: '/trash', label: m.nav_trash, icon: Trash2Icon },
]

const ADMIN: Destination[] = [
  { to: '/admin/users', label: m.nav_users, icon: UsersIcon },
  { to: '/admin/sign-in', label: m.nav_sign_in, icon: KeyRoundIcon },
  { to: '/admin/backups', label: m.nav_backups, icon: DatabaseBackupIcon },
  { to: '/admin/trash', label: m.nav_trash, icon: Trash2Icon },
  { to: '/admin/integrity', label: m.nav_integrity, icon: ShieldCheckIcon },
  { to: '/admin/immich', label: m.nav_immich, icon: ImportIcon },
]

function NavItem({ to, label, icon: Icon }: Destination) {
  const { isMobile, setOpenMobile } = useSidebar()
  const matchRoute = useMatchRoute()
  const text = label()
  return (
    <SidebarMenuItem>
      <SidebarMenuButton
        isActive={Boolean(matchRoute({ to, fuzzy: to !== '/' }))}
        tooltip={text}
        render={<Link to={to} onClick={() => isMobile && setOpenMobile(false)} />}
      >
        <Icon />
        <span>{text}</span>
      </SidebarMenuButton>
    </SidebarMenuItem>
  )
}

function NavGroup({ label, destinations }: { label: string; destinations: Destination[] }) {
  return (
    <SidebarGroup>
      <SidebarGroupLabel>{label}</SidebarGroupLabel>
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

export function AppSidebar({ isAdmin }: { isAdmin: boolean }) {
  return (
    <Sidebar collapsible="icon" variant="inset">
      <SidebarHeader>
        <div className="flex h-12 items-center gap-3 px-1.5">
          <span
            aria-hidden
            className="flex size-8 shrink-0 items-center justify-center rounded-xl bg-primary font-semibold text-primary-foreground"
          >
            {PRODUCT_NAME.slice(0, 1)}
          </span>
          <span className="truncate text-headline group-data-[collapsible=icon]:hidden">{PRODUCT_NAME}</span>
        </div>
      </SidebarHeader>
      <SidebarContent>
        <NavGroup label={m.nav_library()} destinations={LIBRARY} />
        {isAdmin && <NavGroup label={m.nav_admin()} destinations={ADMIN} />}
      </SidebarContent>
      <SidebarRail />
    </Sidebar>
  )
}
