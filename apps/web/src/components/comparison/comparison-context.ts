import { createContext } from 'react'

import type { MediaUrls } from '@/components/media-urls'

import type { Entry } from './use-compared-photos'

export interface Compared {
  entries: readonly Entry[]
  /** Where their pictures come from, as in the grid they were picked in. */
  urls: MediaUrls
  /** The photo it starts at, else the first. */
  from?: string
  /** Runs after some were moved to the trash. */
  onTrashed?: (ids: readonly string[]) => void
}

/** Opens the comparison over the page. It stays when the photos leave the grid they were picked in, as trashed ones do. */
export const ComparisonContext = createContext<(compared: Compared) => void>(() => undefined)
