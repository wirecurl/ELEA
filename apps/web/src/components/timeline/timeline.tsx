import { queryOptions, type QueryObserverResult, useQueries, useQuery, useQueryClient } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useWindowVirtualizer } from '@tanstack/react-virtual'
import { cn } from 'cn'
import { ArchiveIcon, CircleCheckIcon, CircleIcon, HeartIcon, ImagesIcon, MapPinIcon } from 'lucide-react'
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'

import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { useGridKeys } from '@/components/grid/use-grid-keys'
import { GridSelectionBar } from '@/components/selection/grid-selection-bar'
import { Alert, AlertAction, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useSelection } from '@/hooks/use-selection'
import { librariesQuery, timelineBucketsQuery, timelineMonthQuery } from '@/lib/api/endpoints'
import type { TimelineAsset, TimelineBucket, TimelineScope } from '@/lib/api/schema.gen'
import { formatCount, formatMonth } from '@/lib/format'
import { type Item, layout, type Layout, type Metrics, metricsFor, type MonthState } from '@/lib/timeline/layout'
import { searchOf, type TimelineOf, VIEW_ROUTES } from '@/lib/timeline/views'
import { awaitsThumbnail } from '@/lib/upload'
import { m } from '@/paraglide/messages'

import type { RevealRequest } from './reveal'
import { ScopeSwitch } from './scope-switch'
import { TimelineScrubber } from './scrubber'
import { Tile } from './tile'

/** The user's photos and videos by month, newest first, in one or both libraries, in one of the timeline's views. */
export function Timeline({ of, reveal }: { of: TimelineOf; reveal?: RevealRequest }) {
  const navigate = useNavigate()
  const libraries = useQuery(librariesQuery)
  const buckets = useQuery(timelineBucketsQuery(of))
  const showScope = (scope: TimelineScope) => {
    const search = searchOf(scope)
    if (of.place === undefined) void navigate({ to: VIEW_ROUTES[of.view].list, search })
    else void navigate({ to: '/places/$placeId', params: { placeId: String(of.place) }, search })
  }
  const failed = libraries.isError ? libraries : buckets.isError ? buckets : undefined

  let content
  if (failed) {
    content = <LoadError error={failed.error} onRetry={() => void failed.refetch()} />
  } else if (!libraries.isSuccess || !buckets.isSuccess) {
    content = <TimelineSkeleton />
  } else if (buckets.data.length === 0) {
    content = <EmptyTimeline of={of} />
  } else {
    content = <TimelineGrid key={`${of.scope}:${of.place ?? ''}`} of={of} buckets={buckets.data} reveal={reveal} />
  }
  return (
    <div className="flex flex-1 flex-col">
      {libraries.data?.some((library) => library.kind === 'shared') && (
        <div className="pt-1 pb-2">
          <ScopeSwitch scope={of.scope} onChange={showScope} />
        </div>
      )}
      {content}
    </div>
  )
}

function EmptyTimeline({ of: { view, scope, place } }: { of: TimelineOf }) {
  if (place !== undefined) {
    return <PagePlaceholder icon={MapPinIcon} title={m.place_empty_title()} description={m.place_empty_description()} />
  }
  if (view === 'favourites') {
    return (
      <PagePlaceholder
        icon={HeartIcon}
        title={m.favourites_empty_title()}
        description={m.favourites_empty_description()}
      />
    )
  }
  if (view === 'archive') {
    return (
      <PagePlaceholder icon={ArchiveIcon} title={m.archive_empty_title()} description={m.archive_empty_description()} />
    )
  }
  const [title, description] = {
    all: [m.photos_empty_title, m.photos_empty_description],
    personal: [m.photos_empty_personal_title, m.photos_empty_personal_description],
    shared: [m.photos_empty_shared_title, m.photos_empty_shared_description],
  }[scope]
  return <PagePlaceholder icon={ImagesIcon} title={title()} description={description()} />
}

function TimelineSkeleton() {
  return (
    <div role="status" aria-label={m.ui_loading()} className="flex flex-col gap-1 pt-10">
      <Skeleton className="mb-5 h-8 w-48" />
      {[0, 1, 2].map((row) => (
        <div key={row} className="flex gap-1">
          {[1.5, 0.75, 1.33, 1.5, 1].map((aspect, index) => (
            <Skeleton key={index} className="h-32 rounded-none md:h-48" style={{ flexGrow: aspect }} />
          ))}
        </div>
      ))}
    </div>
  )
}

const PENDING: MonthState = { status: 'pending' }
const MONTH_REQUEST_DELAY_MS = 120
const THUMBNAIL_POLL_MS = 3_000

/** A month holding a file just uploaded from this page is asked for again until its thumbnail is made. */
const polledMonthQuery = (of: TimelineOf, month: string) =>
  queryOptions({
    ...timelineMonthQuery(of, month),
    refetchInterval: (query) =>
      query.state.data?.some((asset) => asset.thumbhash === null && awaitsThumbnail(asset.id))
        ? THUMBNAIL_POLL_MS
        : false,
  })

function monthState(result: QueryObserverResult<TimelineAsset[]>): MonthState {
  if (result.data) return { status: 'loaded', assets: result.data }
  return result.isError ? { status: 'error' } : PENDING
}

/** Where the list is on the page and how wide, and where the pinned heading sticks. */
interface Geometry {
  width: number
  top: number
  stickyTop: number
}

function TimelineGrid({ of, buckets, reveal }: { of: TimelineOf; buckets: TimelineBucket[]; reveal?: RevealRequest }) {
  const queryClient = useQueryClient()
  const open = { timeline: of }
  const containerRef = useRef<HTMLDivElement>(null)
  const pinnedRef = useRef<HTMLDivElement>(null)
  const [geometry, setGeometry] = useState<Geometry>({ width: 0, top: 0, stickyTop: 0 })

  useLayoutEffect(() => {
    const container = containerRef.current
    const pinned = pinnedRef.current
    if (!container || !pinned) return
    const update = () => {
      const next = {
        width: container.clientWidth,
        top: container.getBoundingClientRect().top + window.scrollY,
        stickyTop: Number.parseFloat(getComputedStyle(pinned).top) || 0,
      }
      setGeometry((previous) =>
        previous.width === next.width && previous.top === next.top && previous.stickyTop === next.stickyTop
          ? previous
          : next,
      )
    }
    update()
    const observer = new ResizeObserver(update)
    observer.observe(container)
    return () => observer.disconnect()
  }, [])

  const [wanted, setWanted] = useState<readonly string[]>([])
  const combine = useCallback(
    (results: QueryObserverResult<TimelineAsset[]>[]) =>
      new Map(wanted.map((month, index) => [month, results[index] ? monthState(results[index]) : PENDING])),
    [wanted],
  )
  const months = useQueries({ queries: wanted.map((month) => polledMonthQuery(of, month)), combine })

  const metrics = useMemo(() => metricsFor(geometry.width), [geometry.width])
  const timeline = useMemo(
    () => (geometry.width > 0 ? layout(buckets, (month) => months.get(month) ?? PENDING, metrics) : EMPTY_LAYOUT),
    [buckets, months, metrics, geometry.width],
  )
  const offsets = useMemo(() => startsOf(timeline.items), [timeline])
  const headers = useMemo(
    () => timeline.items.flatMap((item, index) => (item.kind === 'header' ? [index] : [])),
    [timeline],
  )

  // The app does not use the React Compiler, and the virtualizer is read afresh on every render.
  // oxlint-disable-next-line react/incompatible-library
  const virtualizer = useWindowVirtualizer({
    count: timeline.items.length,
    estimateSize: useCallback((index: number) => timeline.items[index]?.size ?? 0, [timeline]),
    getItemKey: useCallback((index: number) => timeline.items[index]?.key ?? index, [timeline]),
    overscan: 3,
    scrollMargin: geometry.top,
    scrollPaddingStart: geometry.stickyTop + metrics.labelHeight,
  })
  const virtualItems = virtualizer.getVirtualItems()
  const scrollY = virtualizer.scrollOffset ?? 0

  // Months come into range as headings or placeholders; asking for the heading's loads the month a little early.
  const inRange = virtualItems.flatMap(({ index }) => {
    const item = timeline.items[index]
    return item && (item.kind === 'header' || item.kind === 'placeholder') ? [item.month] : []
  })
  const missing = inRange.filter((month) => !wanted.includes(month)).join(' ')
  const first = wanted.length === 0
  useEffect(() => {
    if (!missing) return
    const add = () => setWanted((current) => [...current, ...new Set(missing.split(' '))])
    if (first) {
      add()
      return
    }
    // A month passed in a fast scroll or a drag of the scrubber is asked for only if it stays in view a moment.
    const timer = setTimeout(add, MONTH_REQUEST_DELAY_MS)
    return () => clearTimeout(timer)
  }, [missing, first])

  const pinned = pinnedHeading(timeline.items, headers, offsets, geometry, metrics, scrollY)
  const bucketOf = useMemo(() => new Map(buckets.map((bucket, index) => [bucket.month, index])), [buckets])
  const headerOf = useMemo(
    () => new Map(headers.map((index) => [timeline.items[index]?.month, index])),
    [headers, timeline],
  )
  const jump = (bucket: number) => {
    const index = headerOf.get(buckets[bucket]?.month)
    if (index === undefined) return
    // The newest month starts at the top; any other is scrolled to where its heading is pinned.
    const top =
      bucket === 0
        ? 0
        : geometry.top + (offsets[index] ?? 0) + metrics.headerHeight - metrics.labelHeight - geometry.stickyTop
    window.scrollTo({ top })
  }
  const scrubbable = buckets.length > 1 && virtualizer.getTotalSize() > 2 * window.innerHeight
  // The oldest months cannot scroll up to the pinned heading; the end of the page stands for the oldest.
  const atEnd = scrollY + window.innerHeight >= document.documentElement.scrollHeight - 1

  // A month that loads changes the height of what is above the reader; keep the month in view where it was.
  const anchor = useRef<{ month: string; delta: number }>(undefined)
  const laidOut = useRef(timeline)
  useLayoutEffect(() => {
    if (laidOut.current === timeline) return
    laidOut.current = timeline
    const index = anchor.current && timeline.items.findIndex((item) => item.key === `header:${anchor.current?.month}`)
    if (!anchor.current || index === undefined || index < 0) return
    const target = geometry.top + (offsets[index] ?? 0) + anchor.current.delta
    if (Math.abs(window.scrollY - target) >= 1) window.scrollTo({ top: target })
  }, [timeline, offsets, geometry.top])
  useLayoutEffect(() => {
    anchor.current =
      pinned && window.scrollY > geometry.top
        ? { month: pinned.month, delta: window.scrollY - geometry.top - (offsets[pinned.index] ?? 0) }
        : undefined
  })

  const shown = useMemo(
    () =>
      new Map(
        timeline.items.flatMap((item) =>
          item.kind === 'row' ? item.row.tiles.map((tile) => [tile.asset.id, tile.asset] as const) : [],
        ),
      ),
    [timeline],
  )
  const order = useMemo(() => [...shown.keys()], [shown])
  const { selection, pick, pickAll, clear: clearSelection } = useSelection(order)
  const keys = useGridKeys({ grid: timeline, virtualizer, container: containerRef, reveal, pick })

  const selected = [...selection.ids].flatMap((id) => {
    const asset = shown.get(id)
    return asset ? [{ ...asset, archived: of.view === 'archive' }] : []
  })

  return (
    <div ref={containerRef} className="relative" style={{ height: virtualizer.getTotalSize() }}>
      {scrubbable && (
        // In the gutter right of the grid, which the page's padding leaves; on phones it reaches a little over it.
        <div className="pointer-events-none absolute inset-y-0 -right-4 z-[6] w-6 sm:-right-6 md:-right-8 md:w-8 lg:-right-12 lg:w-12">
          <div className="pointer-events-auto sticky top-16 h-[calc(100svh-4rem)] pt-2 pb-6 md:top-20 md:h-[calc(100svh-5rem)]">
            <TimelineScrubber
              buckets={buckets}
              current={atEnd ? buckets.length - 1 : pinned ? (bucketOf.get(pinned.month) ?? 0) : 0}
              onJump={jump}
            />
          </div>
        </div>
      )}
      {selected.length > 0 && <GridSelectionBar assets={selected} stacks={of} onClear={clearSelection} />}
      <div
        ref={pinnedRef}
        aria-hidden
        className="sticky top-16 z-[5] overflow-hidden bg-background/90 backdrop-blur-xl md:top-20"
        style={{
          height: metrics.labelHeight,
          marginBottom: -metrics.labelHeight,
          visibility: pinned ? 'visible' : 'hidden',
        }}
      >
        {pinned && (
          <div style={{ transform: `translateY(${pinned.push}px)` }}>
            <MonthLabel month={pinned.month} count={pinned.count} height={metrics.labelHeight} />
          </div>
        )}
      </div>
      {virtualItems.map((virtualItem) => {
        const item = timeline.items[virtualItem.index]
        if (!item) return null
        return (
          <div
            key={virtualItem.key}
            className="absolute top-0 left-0 w-full"
            style={{ height: item.size, transform: `translateY(${virtualItem.start - geometry.top}px)` }}
          >
            {item.kind === 'header' && (
              <div className="group/month flex h-full items-end justify-between gap-2">
                <MonthLabel month={item.month} count={item.count} height={metrics.labelHeight} heading />
                <MonthPick
                  month={item.month}
                  state={months.get(item.month) ?? PENDING}
                  picked={selection.ids}
                  active={selection.ids.size > 0}
                  height={metrics.labelHeight}
                  onPick={pickAll}
                />
              </div>
            )}
            {item.kind === 'row' && (
              <div className="relative" style={{ height: item.row.height }}>
                {item.row.tiles.map((tile) => (
                  <Tile
                    key={tile.asset.id}
                    asset={tile.asset}
                    x={tile.x}
                    width={tile.width}
                    height={item.row.height}
                    open={open}
                    pick={{
                      selected: selection.ids.has(tile.asset.id),
                      active: selection.ids.size > 0,
                      onPick: (range) => pick(tile.asset.id, range),
                    }}
                    focusable={tile.asset.id === keys.tabbable}
                    onFocus={keys.onFocus(tile.asset.id)}
                    onKeyDown={keys.onKeyDown(tile.asset.id)}
                  />
                ))}
              </div>
            )}
            {item.kind === 'placeholder' && <MonthPlaceholder metrics={metrics} />}
            {item.kind === 'error' && (
              <Alert variant="destructive">
                <AlertDescription>{m.timeline_month_error()}</AlertDescription>
                <AlertAction>
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() =>
                      void queryClient.refetchQueries({
                        queryKey: timelineMonthQuery(of, item.month).queryKey,
                      })
                    }
                  >
                    {m.error_retry()}
                  </Button>
                </AlertAction>
              </Alert>
            )}
          </div>
        )
      })}
    </div>
  )
}

const EMPTY_LAYOUT: Layout = { items: [], positions: new Map() }

function startsOf(items: readonly Item[]): number[] {
  const starts: number[] = []
  let start = 0
  for (const item of items) {
    starts.push(start)
    start += item.size
  }
  return starts
}

/**
 * The month whose heading is pinned under the header: the last one whose heading has reached it. The next
 * heading pushes it up as it arrives.
 */
function pinnedHeading(
  items: readonly Item[],
  headers: readonly number[],
  offsets: readonly number[],
  geometry: Geometry,
  metrics: Metrics,
  scrollY: number,
) {
  const line = scrollY + geometry.stickyTop
  const labelTop = (index: number) => geometry.top + (offsets[index] ?? 0) + metrics.headerHeight - metrics.labelHeight
  let low = 0
  let high = headers.length - 1
  let found = -1
  while (low <= high) {
    const middle = (low + high) >> 1
    // Scroll positions snap to device pixels, so a jump to a heading can land a fraction short of it.
    if (labelTop(headers[middle] ?? 0) < line + 1) {
      found = middle
      low = middle + 1
    } else {
      high = middle - 1
    }
  }
  const index = headers[found]
  const item = index === undefined ? undefined : items[index]
  if (index === undefined || item?.kind !== 'header') return undefined
  const next = headers[found + 1]
  const push = next === undefined ? 0 : Math.min(0, labelTop(next) - line - metrics.labelHeight)
  return { index, month: item.month, count: item.count, push }
}

function MonthLabel({
  month,
  count,
  height,
  heading = false,
}: {
  month: string
  count: number
  height: number
  heading?: boolean
}) {
  const Title = heading ? 'h2' : 'p'
  return (
    <div className="flex flex-col justify-center" style={{ height }}>
      <Title className="text-headline md:text-title">{formatMonth(month)}</Title>
      <p className="text-sm text-muted-foreground">{m.timeline_count({ count, shown: formatCount(count) })}</p>
    </div>
  )
}

/** Picks every asset of a month, or puts them back. */
function MonthPick({
  month,
  state,
  picked,
  active,
  height,
  onPick,
}: {
  month: string
  state: MonthState
  picked: ReadonlySet<string>
  /** Some asset is picked, so the control shows without hovering. */
  active: boolean
  height: number
  onPick: (ids: readonly string[]) => void
}) {
  const ids = state.status === 'loaded' ? state.assets.map((asset) => asset.id) : []
  const all = ids.length > 0 && ids.every((id) => picked.has(id))
  const label = all
    ? m.timeline_deselect_month({ month: formatMonth(month) })
    : m.timeline_select_month({ month: formatMonth(month) })
  return (
    <div className="flex shrink-0 items-center" style={{ height }}>
      <Tooltip>
        <TooltipTrigger
          render={
            <Button
              variant="ghost"
              size="icon"
              aria-label={label}
              aria-pressed={all}
              disabled={ids.length === 0}
              onClick={() => onPick(ids)}
              className={cn(
                'rounded-full text-muted-foreground opacity-0 transition-opacity group-hover/month:opacity-100 focus-visible:opacity-100 motion-reduce:transition-none pointer-coarse:opacity-100',
                (active || all) && 'opacity-100',
                all && 'text-primary',
              )}
            />
          }
        >
          {all ? <CircleCheckIcon /> : <CircleIcon />}
        </TooltipTrigger>
        <TooltipContent>{label}</TooltipContent>
      </Tooltip>
    </div>
  )
}

/** Stands in for a month until its assets arrive: tiles of typical shape. */
function MonthPlaceholder({ metrics }: { metrics: Metrics }) {
  const cell = metrics.rowHeight * 1.4
  return (
    <div
      className="size-full animate-pulse bg-muted"
      style={{
        backgroundImage: [
          `repeating-linear-gradient(to bottom, transparent 0 ${metrics.rowHeight}px, var(--background) ${metrics.rowHeight}px ${metrics.rowHeight + metrics.gap}px)`,
          `repeating-linear-gradient(to right, transparent 0 ${cell}px, var(--background) ${cell}px ${cell + metrics.gap}px)`,
        ].join(', '),
      }}
    />
  )
}
