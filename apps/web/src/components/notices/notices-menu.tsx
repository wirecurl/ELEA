import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { cn } from 'cn'
import { BellIcon } from 'lucide-react'
import { useRef, useState } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemTitle } from '@/components/ui/item'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Skeleton } from '@/components/ui/skeleton'
import { librariesQuery, markNoticesSeen, noticesQuery, thumbnailUrl } from '@/lib/api/endpoints'
import type { AssetSummary, TrashNotice } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { formatCount, formatDateTime, formatList } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/**
 * The bell in the header for members of the shared library: how many notices are not seen yet, and the notices
 * themselves, which tell the user what others put in the trash of what they contributed.
 */
export function NoticesMenu() {
  const member = useQuery(librariesQuery).data?.some((library) => library.kind === 'shared') ?? false
  const notices = useInfiniteQuery({ ...noticesQuery, enabled: member })
  const [open, setOpen] = useState(false)
  const popup = useRef<HTMLDivElement>(null)
  if (!member) return null

  const unseen = notices.data?.pages[0]?.unseen ?? 0
  const entries = notices.data?.pages.flatMap((page) => page.notices) ?? []
  let content
  if (notices.isError) {
    content = <LoadError error={notices.error} onRetry={() => void notices.refetch()} />
  } else if (!notices.data) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-24" />
  } else if (entries.length === 0) {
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
          <Button
            variant="ghost"
            size="icon-lg"
            className="relative rounded-full"
            aria-label={unseen > 0 ? m.notices_label_unseen({ shown: formatCount(unseen) }) : m.notices_title()}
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
        <PopoverTitle>{m.notices_title()}</PopoverTitle>
        {content}
      </PopoverContent>
    </Popover>
  )
}

function MarkSeen({ id }: { id: string }) {
  const queryClient = useQueryClient()
  const mutation = useMutation({
    mutationFn: () => markNoticesSeen([id]),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: noticesQuery.queryKey }),
    onError: toastError,
  })
  return (
    <Button variant="ghost" size="sm" disabled={mutation.isPending} onClick={() => mutation.mutate()}>
      {m.notices_mark_seen()}
    </Button>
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
  const command = useCommand()
  const attention = !notice.seenAt
  const inTrash = notice.assetIds.length
  const more = inTrash - notice.previews.length
  const result = outcome(notice)
  const restore = () =>
    command.mutate(
      { type: 'restore', assetIds: notice.assetIds },
      { onSuccess: () => toast.success(m.trash_restored({ count: inTrash, shown: formatCount(inTrash) })) },
    )

  return (
    <Item
      role="listitem"
      size="sm"
      variant={attention ? 'muted' : 'default'}
      className="flex-nowrap items-start gap-2.5"
    >
      <span className={cn('mt-1.5 size-2 shrink-0 rounded-full', attention && 'bg-primary')}>
        {attention && <span className="sr-only">{m.notices_new()}</span>}
      </span>
      <ItemContent className="min-w-0">
        <ItemTitle className="line-clamp-2">
          {m.notices_trashed({
            names: formatList(notice.trashedBy.map((member) => member.name)),
            people: notice.trashedBy.length,
            count: notice.count,
            shown: formatCount(notice.count),
          })}
        </ItemTitle>
        <ItemDescription>{[formatDateTime(notice.updatedAt), result].filter(Boolean).join(' · ')}</ItemDescription>
        {inTrash > 0 && (
          <ul className="mt-1 flex gap-1.5">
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
        )}
        <ItemActions className="mt-1 flex-wrap gap-1">
          {inTrash > 0 && (
            <>
              <Button size="sm" variant="outline" disabled={command.isPending} onClick={restore}>
                {m.trash_restore()}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                nativeButton={false}
                render={<Link to="/trash" search={{ notice: notice.id }} />}
                onClick={onLeave}
              >
                {m.notices_show_in_trash()}
              </Button>
            </>
          )}
          {attention && <MarkSeen id={notice.id} />}
        </ItemActions>
      </ItemContent>
    </Item>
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
          src={thumbnailUrl(asset.id)}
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
