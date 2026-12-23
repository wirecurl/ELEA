import type { Restore, Snapshot } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** Whether a snapshot is being restored now. */
export const isRestoring = (restore: Restore | undefined) =>
  restore !== undefined && !['idle', 'done', 'failed'].includes(restore.state)

/** What a snapshot holds, such as "1,234 photos and videos · 12 albums · 3 accounts". */
export function snapshotContents({ contents }: Pick<Snapshot, 'contents'>): string {
  if (!contents) return m.snapshot_unreadable()
  const { photos, albums, users } = contents
  return [
    m.snapshot_photos({ count: photos, shown: formatCount(photos) }),
    m.snapshot_albums({ count: albums, shown: formatCount(albums) }),
    m.snapshot_users({ count: users, shown: formatCount(users) }),
  ].join(' · ')
}
