import type { Restore, Snapshot } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** Whether a snapshot is being restored now. */
export const isRestoring = (restore: Restore | undefined) =>
  restore !== undefined && !['idle', 'done', 'failed'].includes(restore.state)

/** Why the server made a snapshot on its own; undefined for one of the night or of an admin. */
export function snapshotReason({ beforeRestore, beforeUpdate }: Pick<Snapshot, 'beforeRestore' | 'beforeUpdate'>) {
  if (beforeRestore) return m.snapshot_before_restore()
  if (beforeUpdate) return m.snapshot_before_update()
  return undefined
}

/** What a snapshot holds, such as "1,234 photos and videos · 12 albums · 3 accounts", after why it was made. */
export function describeSnapshot(snapshot: Pick<Snapshot, 'beforeRestore' | 'beforeUpdate' | 'contents'>): string {
  const reason = snapshotReason(snapshot)
  if (!snapshot.contents) return joined([reason, m.snapshot_unreadable()])
  const { photos, albums, users } = snapshot.contents
  return joined([
    reason,
    m.snapshot_photos({ count: photos, shown: formatCount(photos) }),
    m.snapshot_albums({ count: albums, shown: formatCount(albums) }),
    m.snapshot_users({ count: users, shown: formatCount(users) }),
  ])
}

const joined = (parts: (string | undefined)[]) => parts.filter((part) => part !== undefined).join(' · ')
