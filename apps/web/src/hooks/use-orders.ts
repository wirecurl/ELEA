import { ALBUMS_ORDERS } from '@/lib/albums'
import type { AlbumOrder, TimelineOrder } from '@/lib/api/schema.gen'

import { useStoredChoice } from './use-stored-choice'

/** What the timeline of all photos goes by, in this browser. */
export const useTimelineOrder = () => useStoredChoice<TimelineOrder>('elea-timeline-order', ['captured', 'added'])

/** The order of the photos of one album, in this browser. */
export const useAlbumOrder = (album: string) =>
  useStoredChoice<AlbumOrder>(`elea-album-order-${album}`, ['oldest', 'newest', 'added'])

/** What the lists of albums go by, in this browser. */
export const useAlbumsOrder = () => useStoredChoice('elea-albums-order', ALBUMS_ORDERS)
