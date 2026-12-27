import { useQuery } from '@tanstack/react-query'
import type { LinkProps } from '@tanstack/react-router'
import {
  ArchiveIcon,
  ContactRoundIcon,
  CopyIcon,
  EyeOffIcon,
  GalleryVerticalEndIcon,
  HeartIcon,
  ImagesIcon,
  InboxIcon,
  type LucideIcon,
  MapPinIcon,
  SquareLibraryIcon,
  Trash2Icon,
} from 'lucide-react'

import { guestSummaryQuery } from '@/lib/api/endpoints'
import type { NavigationEntry } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

export interface LibraryDestination {
  to: LinkProps['to']
  label: () => string
  icon: LucideIcon
  /** What hides it; the photos always stay. */
  entry?: NavigationEntry
}

const LIBRARY: readonly LibraryDestination[] = [
  { to: '/', label: m.nav_photos, icon: ImagesIcon },
  { to: '/albums', label: m.nav_albums, icon: SquareLibraryIcon, entry: 'albums' },
  { to: '/collections', label: m.nav_collections, icon: GalleryVerticalEndIcon, entry: 'collections' },
  { to: '/people', label: m.nav_people, icon: ContactRoundIcon, entry: 'people' },
  { to: '/places', label: m.nav_places, icon: MapPinIcon, entry: 'places' },
  { to: '/favourites', label: m.nav_favourites, icon: HeartIcon, entry: 'favourites' },
  { to: '/archive', label: m.nav_archive, icon: ArchiveIcon, entry: 'archive' },
  // Always there and without a number, so that it tells nobody whether anything is hidden.
  { to: '/hidden', label: m.nav_hidden, icon: EyeOffIcon },
  { to: '/duplicates', label: m.nav_duplicates, icon: CopyIcon, entry: 'duplicates' },
  { to: '/guest-photos', label: m.nav_guests, icon: InboxIcon, entry: 'guestPhotos' },
  { to: '/trash', label: m.nav_trash, icon: Trash2Icon, entry: 'trash' },
]

/** Where the library leads, whether the user hid it or not. */
export function useLibraryDestinations(): readonly LibraryDestination[] {
  const guests = useQuery(guestSummaryQuery).data
  // Most households never let guests add anything.
  const hasGuests = guests !== undefined && (guests.enabled || guests.waiting + guests.refused > 0)
  return hasGuests ? LIBRARY : LIBRARY.filter(({ entry }) => entry !== 'guestPhotos')
}
