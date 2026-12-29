import type { AssetEdit, AssetKind, AssetTrim, PhotoContent, TimelineStack } from '@/lib/api/schema.gen'
import type { Dated } from '@/lib/capture-time'
import type { Placed } from '@/lib/permissions'

/** What the actions need to know of an asset. */
export interface ActionAsset extends Placed, Dated {
  kind: AssetKind
  favourite: boolean
  archived: boolean
  livePhoto: boolean
  /** Missing where a list does not say whether it is edited. */
  edit?: AssetEdit | null
  /** The same for a trimmed video. */
  trim?: AssetTrim | null
  /** The stack a grid shows it for. */
  stack?: TimelineStack | null
}

/** A change after which the assets may no longer belong where they are shown. */
export type AssetChange = 'archived' | 'hidden' | 'moved' | 'trashed' | 'added' | 'redated' | `no-${PhotoContent}`
