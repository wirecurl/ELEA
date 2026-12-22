import type { DuplicateGroup, KeepReason } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

const REASONS: Record<KeepReason, () => string> = {
  sharedLibrary: m.duplicates_reason_shared_library,
  morePixels: m.duplicates_reason_more_pixels,
  originalFormat: m.duplicates_reason_original_format,
  moreMetadata: m.duplicates_reason_more_metadata,
  largerFile: m.duplicates_reason_larger_file,
  arrivedFirst: m.duplicates_reason_arrived_first,
}

/** Why the keep rule suggests the asset it does, such as "most pixels". */
export const keepReasonText = (reason: KeepReason) => REASONS[reason]()

/** What the group holds, such as "2 versions of the same photo". */
export function groupTitle(group: DuplicateGroup): string {
  if (group.kind === 'personalCopy') return m.duplicates_personal_copy_title()
  const count = group.assets.length
  return group.assets[0]?.kind === 'video'
    ? m.duplicates_similar_video({ count })
    : m.duplicates_similar_photo({ count })
}
