import { cn } from 'cn'
import { ZoomInIcon, ZoomOutIcon } from 'lucide-react'
import { type ReactNode, useSyncExternalStore } from 'react'

import { SortMenu } from '@/components/sort-menu'
import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useTimelineOrder } from '@/hooks/use-orders'
import type { TimelineBucket } from '@/lib/api/schema.gen'
import { formatMonth } from '@/lib/format'
import { type Grid, monthAt } from '@/lib/timeline/grid'
import type { TimelineOf } from '@/lib/timeline/views'
import { subscribeScroll } from '@/lib/window-scroll'
import { m } from '@/paraglide/messages'

import { monthDetail, monthTitle } from './labels'

/** Where the grid is on the page: its top in the document and the height of the header over it. */
export interface Placement {
  top: number
  toolbar: number
}

/**
 * Names in the header what is in view as soon as the first month's heading goes under it: the month with where its
 * photos were taken and how many there are, or at the densest levels the span of months on screen.
 */
export function HeaderTitle({
  grid,
  of,
  buckets,
  placement,
}: {
  grid: Grid
  of: TimelineOf
  buckets: readonly TimelineBucket[]
  placement: Placement
}) {
  const shown = useSyncExternalStore(subscribeScroll, () => {
    // The month whose heading has begun to go under the header, or -1 while the first heading is wholly below it.
    const under = window.scrollY - placement.top + placement.toolbar
    const top = under > 0 ? monthAt(grid, under + grid.metrics.headingHeight) : -1
    if (top < 0 || grid.metrics.sections) return String(top)
    return `${top}:${monthAt(grid, window.scrollY - placement.top + window.innerHeight)}`
  })
  const [newest = -1, oldest = newest] = shown.split(':').map(Number)
  const bucket = buckets[newest]
  if (!bucket) return null
  const span = buckets[oldest]
  const spans = span && oldest !== newest
  const title = spans
    ? m.timeline_span({ from: formatMonth(span.month), to: formatMonth(bucket.month) })
    : formatMonth(bucket.month)
  const fullTitle = spans ? title : monthTitle(bucket.month, of.order)
  return (
    <p
      data-header-title
      aria-hidden
      className="flex min-w-0 animate-in items-baseline gap-3 duration-150 fade-in motion-reduce:animate-none"
    >
      {/* Phones and tablets have room for the month alone beside the header's buttons. */}
      <span className={cn('truncate text-headline lg:shrink-0', fullTitle !== title && 'lg:hidden')}>{title}</span>
      {fullTitle !== title && <span className="hidden shrink-0 text-headline lg:block">{fullTitle}</span>}
      {grid.metrics.sections && (
        <span className="hidden truncate text-sm font-medium text-muted-foreground lg:block">
          {monthDetail(bucket, of.place === undefined)}
        </span>
      )}
    </p>
  )
}

/** Chooses what the timeline goes by, and shows it from its start. Where room is short, it gives way to the title. */
export function TimelineOrderMenu() {
  const [order, setOrder] = useTimelineOrder()
  return (
    <div className="max-lg:group-has-[[data-header-title]]/header:hidden">
      <SortMenu
        items={[
          { value: 'captured', label: m.sort_captured() },
          { value: 'added', label: m.sort_added() },
        ]}
        value={order}
        onChange={(next) => {
          setOrder(next)
          window.scrollTo({ top: 0 })
        }}
      />
    </div>
  )
}

/** Larger and smaller tiles, as `+` and `-` do on the grid. */
export function ZoomControls({
  level,
  levels,
  onZoom,
}: {
  level: number
  levels: number
  /** Positive steps make the tiles smaller. */
  onZoom: (step: number) => void
}) {
  return (
    <div className="hidden items-center sm:flex">
      <ZoomButton label={m.timeline_zoom_out()} disabled={level >= levels - 1} onClick={() => onZoom(1)}>
        <ZoomOutIcon />
      </ZoomButton>
      <ZoomButton label={m.timeline_zoom_in()} disabled={level <= 0} onClick={() => onZoom(-1)}>
        <ZoomInIcon />
      </ZoomButton>
    </div>
  )
}

function ZoomButton({
  label,
  disabled,
  onClick,
  children,
}: {
  label: string
  disabled: boolean
  onClick: () => void
  children: ReactNode
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={<Button variant="ghost" size="icon" aria-label={label} disabled={disabled} onClick={onClick} />}
      >
        {children}
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}
