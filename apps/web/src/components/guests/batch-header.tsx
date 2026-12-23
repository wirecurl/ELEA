import { CheckCheckIcon, UserIcon } from 'lucide-react'

import { EntryContextMenu } from '@/components/entry-menus'
import { Button } from '@/components/ui/button'
import type { GuestBatch } from '@/lib/api/schema.gen'
import type { EntryGroups } from '@/lib/entries'
import { formatDate, formatDateTime } from '@/lib/format'
import { batchText } from '@/lib/guests/owner'
import { m } from '@/paraglide/messages'

/** The height of {@link BatchHeader}, which the grid has to know beforehand. */
export const BATCH_HEADER_HEIGHT = 96

/** Over the pictures a guest sent in one go: who, when, through which link, and until when they are kept. */
export function BatchHeader({
  batch,
  deletedAt,
  menu,
  onPickAll,
}: {
  batch: GuestBatch
  /** When the server deletes them, unless each says so itself. */
  deletedAt?: string
  menu: EntryGroups
  onPickAll: () => void
}) {
  const name = m.guest_named({ name: batch.guestName })
  return (
    <EntryContextMenu
      groups={menu}
      render={<div className="flex h-full flex-col justify-end gap-0.5 px-3 pb-3 md:px-4" />}
    >
      <div className="flex items-center justify-between gap-3">
        <h2 className="flex min-w-0 items-center gap-2 text-headline [&>svg]:size-4 [&>svg]:shrink-0">
          <UserIcon aria-hidden className="text-muted-foreground" />
          <span className="truncate">{name}</span>
        </h2>
        <Button variant="outline" size="sm" aria-label={m.guests_pick_all_label({ name })} onClick={onPickAll}>
          <CheckCheckIcon data-icon="inline-start" />
          {m.guests_pick_all()}
        </Button>
      </div>
      <p className="truncate text-sm text-muted-foreground">{batchText(batch)}</p>
      <p className="truncate text-sm text-muted-foreground">
        {[formatDateTime(batch.createdAt), deletedAt && m.guests_deleted_on({ date: formatDate(deletedAt) })]
          .filter(Boolean)
          .join(' · ')}
      </p>
    </EntryContextMenu>
  )
}
