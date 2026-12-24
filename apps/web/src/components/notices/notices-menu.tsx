import { useInfiniteQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { BellIcon, ChevronRightIcon } from 'lucide-react'
import { useRef, useState } from 'react'
import { toast } from 'sonner'

import { IconButton, IconLink } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { ItemGroup } from '@/components/ui/item'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Skeleton } from '@/components/ui/skeleton'
import { noticesQuery, thumbnailUrl } from '@/lib/api/endpoints'
import type { AlbumNotice, AssetSummary, GuestNotice, TrashNotice } from '@/lib/api/schema.gen'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { formatCount, formatDate, formatDateTime, formatList } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { AlertEntry } from './alert-entry'
import { Entry } from './entry'

/**
 * The bell in the header: what needs the user's attention, such as a full disk or a phone that stopped backing up,
 * albums others shared with them, photos guests sent through links, and what others put in the trash of what the user
 * contributed to the shared library, with how many of it are not seen yet.
 */
export function NoticesMenu() {
  const notices = useInfiniteQuery(noticesQuery)
  const [open, setOpen] = useState(false)
  const popup = useRef<HTMLDivElement>(null)

  const latest = notices.data?.pages[0]
  const alerts = latest?.alerts ?? []
  const albums = latest?.albums ?? []
  const guests = latest?.guests ?? []
  const unseen = (latest?.unseen ?? 0) + [...alerts, ...albums, ...guests].filter((entry) => !entry.seenAt).length
  const entries = notices.data?.pages.flatMap((page) => page.notices) ?? []
  let content
  if (notices.isError) {
    content = <LoadError error={notices.error} onRetry={() => void notices.refetch()} />
  } else if (!notices.data) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-24" />
  } else if (alerts.length + albums.length + guests.length + entries.length === 0) {
    content = (
      <div className="flex flex-col gap-1 py-6 text-center">
        <p className="font-medium">{m.notices_empty()}</p>
        <p className="text-muted-foreground">{m.notices_empty_description()}</p>
      </div>
    )
  } else {
    content = (
      <ScrollArea className="-mx-2 [&>[data-slot=scroll-area-viewport]]:max-h-[min(32rem,70vh)]">
        <ItemGroup className="gap-1 px-2">
          {alerts.map((alert) => (
            <AlertEntry key={alert.id} alert={alert} onLeave={() => setOpen(false)} />
          ))}
          {guests.map((notice) => (
            <GuestEntry key={notice.id} notice={notice} onLeave={() => setOpen(false)} />
          ))}
          {albums.map((notice) => (
            <AlbumEntry key={notice.id} notice={notice} onLeave={() => setOpen(false)} />
          ))}
          {entries.map((notice) => (
            <NoticeEntry key={notice.id} notice={notice} onLeave={() => setOpen(false)} />
          ))}
        </ItemGroup>
        {notices.hasNextPage && (
          <Button
            variant="ghost"
            size="sm"
            className="mx-2 mt-1"
            disabled={notices.isFetchingNextPage}
            onClick={() => void notices.fetchNextPage()}
          >
            {m.notices_more()}
          </Button>
        )}
      </ScrollArea>
    )
  }

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <IconButton
            size="icon-lg"
            className="relative rounded-full"
            label={unseen > 0 ? m.notices_label_unseen({ shown: formatCount(unseen) }) : m.notices_title()}
          />
        }
      >
        <BellIcon aria-hidden />
        {unseen > 0 && (
          <Badge aria-hidden className="absolute top-0.5 right-0.5 h-4 min-w-4 px-1 text-[0.625rem] tabular-nums">
            {formatCount(unseen)}
          </Badge>
        )}
      </PopoverTrigger>
      <PopoverContent
        ref={popup}
        // On the panel itself: Enter right after opening must not restore a notice's photos.
        initialFocus={popup}
        align="end"
        className="w-[min(26rem,calc(100vw-2rem))] gap-3"
      >
        <PopoverTitle className="max-[16rem]:hyphens-auto">{m.notices_title()}</PopoverTitle>
        {content}
      </PopoverContent>
    </Popover>
  )
}

function AlbumEntry({ notice, onLeave }: { notice: AlbumNotice; onLeave: () => void }) {
  return (
    <Entry
      id={notice.id}
      seenAt={notice.seenAt}
      title={m.notices_album({ name: notice.owner.name, album: notice.name })}
      description={[
        formatDateTime(notice.createdAt),
        notice.role === 'viewer' ? m.notices_album_viewer() : m.notices_album_contributor(),
      ].join(' · ')}
      actions={
        <Button
          size="sm"
          variant="secondary"
          nativeButton={false}
          render={<Link to="/albums/$albumId" params={{ albumId: notice.albumId }} />}
          onClick={onLeave}
        >
          {m.notices_album_open()}
        </Button>
      }
    />
  )
}

function GuestEntry({ notice, onLeave }: { notice: GuestNotice; onLeave: () => void }) {
  const { count, album, expiresAt } = notice
  const name = m.guest_named({ name: notice.guestName })
  const text = { name, count, shown: formatCount(count) }
  const title = expiresAt
    ? m.notices_guests_expire({ count, shown: text.shown, date: formatDate(expiresAt) })
    : notice.others
      ? m.notices_guests_others(text)
      : m.notices_guests(text)
  return (
    <Entry
      id={notice.id}
      seenAt={notice.seenAt}
      title={title}
      description={[formatDateTime(notice.updatedAt), album != null && m.guests_for_album({ album })]
        .filter(Boolean)
        .join(' · ')}
      actions={
        <Button
          size="sm"
          variant="secondary"
          nativeButton={false}
          render={<Link to="/guest-photos" />}
          onClick={onLeave}
        >
          {m.notices_guests_open()}
        </Button>
      }
    />
  )
}

/** How many of a notice's assets are deleted for good, when some are. */
function outcome(notice: TrashNotice): string | undefined {
  if (notice.deleted === 0) return undefined
  const inTrash = notice.assetIds.length
  return [
    inTrash > 0 && m.notices_in_trash({ shown: formatCount(inTrash) }),
    m.notices_deleted({ shown: formatCount(notice.deleted) }),
  ]
    .filter(Boolean)
    .join(' · ')
}

function NoticeEntry({ notice, onLeave }: { notice: TrashNotice; onLeave: () => void }) {
  const command = useBatchedCommand()
  const inTrash = notice.assetIds.length
  const more = inTrash - notice.previews.length
  const result = outcome(notice)
  const restore = async () => {
    const { done } = await command.send(notice.assetIds, (assetIds) => ({ type: 'restore', assetIds }))
    if (done.length > 0) toast.success(m.trash_restored({ count: done.length, shown: formatCount(done.length) }))
  }

  return (
    <Entry
      id={notice.id}
      seenAt={notice.seenAt}
      title={m.notices_trashed({
        names: formatList(notice.trashedBy.map((member) => member.name)),
        people: notice.trashedBy.length,
        count: notice.count,
        shown: formatCount(notice.count),
      })}
      description={[formatDateTime(notice.updatedAt), result].filter(Boolean).join(' · ')}
      details={
        inTrash > 0 && (
          <div className="relative mt-1 flex w-fit items-center gap-1.5">
            <ul className="flex gap-1.5">
              {notice.previews.map((asset) => (
                <li key={asset.id}>
                  <Thumbnail asset={asset} />
                </li>
              ))}
              {more > 0 && (
                <li
                  aria-label={m.notices_more_previews({ count: more, shown: formatCount(more) })}
                  className="flex size-12 items-center justify-center rounded-lg bg-muted text-xs font-medium text-muted-foreground tabular-nums"
                >
                  <span aria-hidden>+{formatCount(more)}</span>
                </li>
              )}
            </ul>
            <ChevronRightIcon aria-hidden className="size-4 shrink-0 text-muted-foreground" />
            {/* Over the pictures, which stay a list for screen readers. */}
            <IconLink
              label={m.notices_show_in_trash()}
              render={<Link to="/trash" search={{ notice: notice.id }} onClick={onLeave} />}
              className="absolute inset-0 size-auto rounded-lg hover:bg-foreground/5"
            />
          </div>
        )
      }
      actions={
        inTrash > 0 && (
          <Button size="sm" variant="secondary" disabled={command.pending} onClick={() => void restore()}>
            {m.trash_restore()}
          </Button>
        )
      }
    />
  )
}

function Thumbnail({ asset }: { asset: AssetSummary }) {
  const [loaded, setLoaded] = useState(true)
  const placeholder = asset.thumbhash ? thumbhashUrl(asset.thumbhash) : undefined
  return (
    <span
      className="block size-12 overflow-hidden rounded-lg bg-muted bg-cover bg-center"
      style={{ backgroundImage: placeholder ? `url(${placeholder})` : undefined }}
    >
      {loaded && (
        <img
          src={thumbnailUrl(asset.id, asset.thumbhash)}
          alt={asset.kind === 'video' ? m.tile_video() : m.tile_photo()}
          decoding="async"
          draggable={false}
          onError={() => setLoaded(false)}
          className="size-full object-cover"
        />
      )}
    </span>
  )
}
