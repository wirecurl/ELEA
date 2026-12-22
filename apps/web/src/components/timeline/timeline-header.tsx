import { ZoomInIcon, ZoomOutIcon } from 'lucide-react'
import { type ReactNode, useSyncExternalStore } from 'react'

import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import type { TimelineBucket } from '@/lib/api/schema.gen'
import { formatMonth } from '@/lib/format'
import { type Grid, monthAt } from '@/lib/timeline/grid'
import { subscribeScroll } from '@/lib/window-scroll'
import { m } from '@/paraglide/messages'

import { monthDetail } from './labels'

/** Where the grid is on the page: its top in the document and the height of the header over it. */
export interface Placement {
  top: number
  toolbar: number
}

/**
 * Names in the header what is in view once the first month's heading goes under it: the month with where its
 * photos were taken and how many there are, or at the densest levels the span of months on screen.
 */
export function HeaderTitle({
  grid,
  buckets,
  placement,
  showPlaces,
}: {
  grid: Grid
  buckets: readonly TimelineBucket[]
  placement: Placement
  showPlaces: boolean
}) {
  const shown = useSyncExternalStore(subscribeScroll, () => {
    // The month whose heading is half under the header, or -1 while the first heading is still below it.
    const line = window.scrollY - placement.top + placement.toolbar + grid.metrics.headingHeight / 2
    const top = monthAt(grid, line)
    if (top < 0 || grid.metrics.sections) return String(top)
    return `${top}:${monthAt(grid, window.scrollY - placement.top + window.innerHeight)}`
  })
  const [newest = -1, oldest = newest] = shown.split(':').map(Number)
  const bucket = buckets[newest]
  if (!bucket) return null
  const span = buckets[oldest]
  const title =
    span && oldest !== newest
      ? m.timeline_span({ from: formatMonth(span.month), to: formatMonth(bucket.month) })
      : formatMonth(bucket.month)
  return (
    <p
      data-header-title
      aria-hidden
      className="flex min-w-0 animate-in items-baseline gap-3 duration-150 fade-in motion-reduce:animate-none"
    >
      <span className="shrink-0 text-headline md:text-title">{title}</span>
      {grid.metrics.sections && (
        <span className="truncate text-sm font-medium text-muted-foreground md:text-base">
          {monthDetail(bucket, showPlaces)}
        </span>
      )}
    </p>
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
