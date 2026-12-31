import { queryOptions, type QueryObserverResult, useQueries, useQueryClient } from '@tanstack/react-query'
import { useNavigate, useRouter } from '@tanstack/react-router'
import { cn } from 'cn'
import { CircleCheckIcon, CircleIcon } from 'lucide-react'
import {
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react'
import { createPortal } from 'react-dom'

import { HeaderActions } from '@/components/header-actions'
import { useHeaderSlots } from '@/components/header-slots'
import { ActionAlert } from '@/components/action-alert'
import { focusTile } from '@/components/grid/focus-tile'
import { timelineShortcuts } from '@/components/grid/grid-shortcuts'
import { TileContextMenu } from '@/components/grid/tile-context-menu'
import { useTileDrag } from '@/components/grid/use-tile-drag'
import { IconButton } from '@/components/icon-button'
import { useContentPhotos } from '@/components/corrections/use-content-photos'
import { usePersonPhotos } from '@/components/people/use-person-photos'
import type { ActionAsset } from '@/components/selection/action-asset'
import { AssetMenu } from '@/components/selection/asset-menu'
import { GridSelectionBar } from '@/components/selection/grid-selection-bar'
import { WaitingBar } from '@/components/selection/select-all'
import { GridSlideshow } from '@/components/slideshow/grid-slideshow'
import { AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'

import { SelectAllContext, useSelectAllKey } from '@/hooks/use-select-all'
import { useSelection } from '@/hooks/use-selection'
import { useShortcutsOf } from '@/hooks/use-shortcuts'
import { useWaitingPick } from '@/hooks/use-waiting-pick'
import { timelinePartQuery } from '@/lib/api/endpoints'
import type { TimelineAsset, TimelineBucket } from '@/lib/api/schema.gen'
import { inPopup } from '@/lib/context-menu'
import { type DrawnEdits, inDrawnShape, useDrawnEdits } from '@/lib/drawn-edits'
import { formatMonth } from '@/lib/format'
import { decodeThumbhashes } from '@/lib/thumbhash'
import { aspectCode } from '@/lib/timeline/aspects'
import {
  defaultLevel,
  type Grid,
  gridLayout,
  gridMetrics,
  type GridSection,
  levelCount,
  monthAt,
  monthsIn,
  neighbourOf,
  rectOf,
  tileAt,
  tilesIn,
} from '@/lib/timeline/grid'
import type { Direction } from '@/lib/timeline/layout'
import { aspectsOf, type MonthPart, partsIn, partsOf, placeParts } from '@/lib/timeline/parts'
import { showsEverything, type TimelineOf } from '@/lib/timeline/views'
import { durationToken, easingToken } from '@/lib/tokens'
import { awaitsThumbnail } from '@/lib/upload'
import { scrollDirection, scrollsFast, subscribeScroll } from '@/lib/window-scroll'
import { m } from '@/paraglide/messages'

import { GridBlock } from './grid-tile'
import { monthDetail, monthTitle } from './labels'
import type { RevealRequest } from './reveal'
import { TimelineScrubber } from './scrubber'
import { tileLink, timelineAssetLink } from './tile-link'
import { HeaderTitle, type Placement, TimelineOrderMenu, ZoomControls } from './timeline-header'

type PartState =
  | {
      status: 'loaded'
      /** As the server lists them. */
      listed: TimelineAsset[]
      /** In the shape they show in. */
      assets: readonly TimelineAsset[]
      aspects: string
    }
  | { status: 'pending' }
  | { status: 'error' }

const PENDING: PartState = { status: 'pending' }
const THUMBNAIL_POLL_MS = 3_000
/** To pick what is not loaded, this many parts are asked for at a time, so that thumbnails still get through. */
const PARTS_AT_ONCE = 3
/**
 * Tiles are mounted in blocks of this many, the same at every zoom level, so a zoom moves the tiles a block holds
 * instead of making them anew.
 */
const BLOCK = 64
/** Cells at least this large show blurred placeholders, which are decoded a part at a time. */
const BLURRED_FROM = 40
/** Ctrl and the wheel, or a pinch on a touchpad, zoom a level per this much wheel movement: a notch of a mouse wheel. */
const WHEEL_STEP = 100
/** Two fingers zoom a level each time the distance between them grows or shrinks by this factor. */
const PINCH_STEP = 1.35
const ARROWS: Partial<Record<string, Direction>> = {
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ArrowUp: 'up',
  ArrowDown: 'down',
}

/** What to pick: everything, a month, or all from the anchor of the selection, else from `from`, to a photo. */
type Pick = 'all' | { month: string } | { to: string; from?: string }

/** A part holding a file just uploaded from this page is asked for again until its thumbnail is made. */
const polledPartQuery = (of: TimelineOf, part: MonthPart) =>
  queryOptions({
    ...timelinePartQuery(of, part),
    refetchInterval: (query) =>
      query.state.data?.some((asset) => asset.thumbhash === null && awaitsThumbnail(asset.id))
        ? THUMBNAIL_POLL_MS
        : false,
  })

const aspectsOfAssets = new WeakMap<readonly TimelineAsset[], string>()

function partState(result: QueryObserverResult<TimelineAsset[]>, drawn: DrawnEdits): PartState {
  const listed = result.data
  if (listed) {
    const assets = inDrawnShape(listed, drawn)
    let aspects = aspectsOfAssets.get(assets)
    if (aspects === undefined) {
      aspects = assets.map((asset) => aspectCode(asset.aspectRatio)).join('')
      aspectsOfAssets.set(assets, aspects)
    }
    return { status: 'loaded', listed, assets, aspects }
  }
  return result.isError ? { status: 'error' } : PENDING
}

/** Lays the sections out at a level when first asked for; a zoom needs the next level before it is shown. */
function layoutsOf(sections: readonly GridSection[], width: number, textScale: number) {
  const layouts = new Map<number, Grid>()
  return (level: number) => {
    const known = layouts.get(level)
    if (known) return known
    const made = gridLayout(sections, gridMetrics(width, level, textScale))
    layouts.set(level, made)
    return made
  }
}

/** How much larger than the usual 16 pixels the reader has set text. */
const textScaleOf = (root: HTMLElement) => Number.parseFloat(getComputedStyle(root).fontSize) / 16 || 1

/** The zoom level chosen last in this page's life, so the timelines keep it. */
let chosenLevel: number | undefined

/** The part of the grid that is mounted, in grid coordinates. */
interface Range {
  top: number
  bottom: number
}

/** How far beyond the viewport tiles are mounted, in viewports, behind and ahead of the way the page moves. */
function reachOf(cell: number) {
  // Dense levels hold a thousand tiles per screen; they mount less around it.
  return cell >= 60 ? { behind: 0.5, ahead: 1.5 } : { behind: 0.2, ahead: 0.6 }
}

/** The range to mount around a viewport at `top`, reaching further in the direction the page moves. */
function rangeAround(top: number, height: number, direction: 1 | -1, cell: number): Range {
  const { behind, ahead } = reachOf(cell)
  return direction > 0
    ? { top: top - behind * height, bottom: top + (1 + ahead) * height }
    : { top: top - ahead * height, bottom: top + (1 + behind) * height }
}

/** Whether `range` still holds the viewport at `top` with half its reach to spare on both sides. */
function covers(range: Range, top: number, height: number, cell: number) {
  const { behind } = reachOf(cell)
  return range.top <= top - (behind / 2) * height && range.bottom >= top + (1 + behind / 2) * height
}

interface Block {
  key: string
  /** The index of its part. */
  part: number
  from: number
  to: number
}

/** A zoom on its way: where the grid was, and where the page is to scroll in the new one. */
interface Morph {
  from: Grid
  fromScroll: number
  scroll: number
}

export function TimelineGrid({
  of,
  buckets,
  sharedLibraryId,
  reveal,
}: {
  of: TimelineOf
  buckets: TimelineBucket[]
  /** The shared library where the user's own assets are shown beside it, to mark its assets. */
  sharedLibraryId?: string
  reveal?: RevealRequest
}) {
  const queryClient = useQueryClient()
  const router = useRouter()
  const navigate = useNavigate()
  const slots = useHeaderSlots()
  const containerRef = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(0)
  const [textScale, setTextScale] = useState(1)
  const [placement, setPlacement] = useState<Placement>({ top: 0, toolbar: 0 })

  useLayoutEffect(() => {
    const container = containerRef.current
    if (!container) return
    let measured: number | undefined
    const update = () => {
      setWidth(container.clientWidth)
      setTextScale(textScaleOf(document.documentElement))
      const top = container.getBoundingClientRect().top + window.scrollY
      // Unrounded, like the grid's top: a header of 63.99 pixels would otherwise put the first heading under it.
      const toolbar = slots.header?.getBoundingClientRect().height ?? 0
      setPlacement((previous) => (previous.top === top && previous.toolbar === toolbar ? previous : { top, toolbar }))
      // What appears or goes above the grid, such as a notice, leaves the photos in view where they are.
      if (measured !== undefined && window.scrollY > measured - toolbar) window.scrollBy({ top: top - measured })
      measured = top
    }
    update()
    // The grid moves down when something above it appears, such as a notice; the body then grows.
    const observer = new ResizeObserver(update)
    observer.observe(container)
    observer.observe(document.body)
    return () => observer.disconnect()
  }, [slots.header])

  const parts = useMemo(() => new Map(buckets.flatMap(partsOf).map((part) => [part.key, part])), [buckets])
  // By their keys, which stay when the months change.
  const [wanted, setWanted] = useState<readonly string[]>([])
  const asked = useMemo(() => wanted.flatMap((key) => parts.get(key) ?? []), [wanted, parts])
  const drawn = useDrawnEdits()
  const combine = useCallback(
    (results: QueryObserverResult<TimelineAsset[]>[]) =>
      new Map(asked.map(({ key }, index) => [key, results[index] ? partState(results[index], drawn) : PENDING])),
    [asked, drawn],
  )
  const states = useQueries({ queries: asked.map((part) => polledPartQuery(of, part)), combine })

  // Laid out by the aspect ratios of the loaded parts, else those the buckets promise; the same until a part changes.
  const sectionsKey = buckets
    .map((bucket) => {
      const shapes = partsOf(bucket).map((part) => {
        const state = states.get(part.key)
        return state?.status === 'loaded' ? state.aspects : aspectsOf(part, bucket.aspects)
      })
      return `${bucket.month}:${shapes.join('.')}`
    })
    .join(',')
  const { sections, placed } = useMemo(() => {
    const months =
      sectionsKey === ''
        ? []
        : sectionsKey.split(',').map((section) => {
            const [month = '', shapes = ''] = section.split(':')
            return { month, shapes: shapes.split('.') }
          })
    return {
      sections: months.map(({ month, shapes }): GridSection => ({ month, aspects: shapes.join('') })),
      placed: placeParts(months),
    }
  }, [sectionsKey])
  const layoutAt = useMemo(() => layoutsOf(sections, width, textScale), [sections, width, textScale])
  const levels = levelCount(width)
  const [chosen, setChosen] = useState(chosenLevel)
  const level = Math.min(chosen ?? defaultLevel(width), levels - 1)
  const grid = layoutAt(level)
  const { metrics } = grid

  const morph = useRef<Morph>(undefined)
  // The grid changed under the reader: a zoom scrolls to its anchor and morphs, anything else keeps the top in place.
  const shownGrid = useRef(grid)
  useLayoutEffect(() => {
    const previous = shownGrid.current
    shownGrid.current = grid
    if (previous === grid) return
    const pending = morph.current
    morph.current = undefined
    if (pending) {
      window.scrollTo({ top: pending.scroll })
      animateMorph(containerRef.current, pending, grid, placement.top, window.scrollY)
      return
    }
    // At the top of the page the page stays there, even while the grid's place is not measured yet.
    const viewTop = window.scrollY - placement.top + placement.toolbar
    if (window.scrollY <= 0 || viewTop <= 0 || previous.x.length === 0) return
    const index = tileAt(previous, 0, viewTop)
    if (index === undefined || index >= grid.x.length) return
    const offset = rectOf(previous, index).y - viewTop
    window.scrollTo({ top: placement.top + rectOf(grid, index).y - offset - placement.toolbar })
  }, [grid, placement.top, placement.toolbar])

  const [range, setRange] = useState<Range>({ top: 0, bottom: 0 })
  const [inView, setInView] = useState<readonly [number, number]>([0, 0])
  const fast = useSyncExternalStore(subscribeScroll, scrollsFast)
  useLayoutEffect(() => {
    // A new grid, such as a zoom, needs only what is on screen mounted at once; its reach follows a frame later.
    const update = (onScreenSuffices = false) => {
      const top = window.scrollY - placement.top
      const height = window.innerHeight
      setRange((current) =>
        covers(current, top, height, grid.metrics.cell) ||
        (onScreenSuffices && current.top <= top && current.bottom >= top + height)
          ? current
          : rangeAround(top, height, scrollDirection(), grid.metrics.cell),
      )
      const [from, to] = partsIn(placed, ...tilesIn(grid, top, top + height))
      setInView((current) => (current[0] === from && current[1] === to ? current : [from, to]))
    }
    const onChange = () => update()
    update(true)
    const frame = requestAnimationFrame(onChange)
    window.addEventListener('resize', onChange)
    const unsubscribe = subscribeScroll(onChange)
    return () => {
      cancelAnimationFrame(frame)
      window.removeEventListener('resize', onChange)
      unsubscribe()
    }
  }, [grid, placed, placement.top])

  // The parts in reach are asked for; while the page flies past, only those on screen.
  const [rangeFrom, rangeTo] = monthsIn(grid, range.top, range.bottom)
  const [tileFrom, tileTo] = tilesIn(grid, range.top, range.bottom)
  const [partFrom, partTo] = partsIn(placed, tileFrom, tileTo)
  const reachable = fast ? inView : [partFrom, partTo]
  const missing = placed
    .slice(reachable[0], reachable[1])
    .map((part) => part.key)
    .filter((key) => !wanted.includes(key))

  // Placeholders are decoded a part at a time, off the main thread, as parts arrive.
  const [decoded, setDecoded] = useState<ReadonlyMap<string, TimelineAsset[]>>(new Map())
  const decoding = useRef(new WeakSet<TimelineAsset[]>())
  const blurred = metrics.cell >= BLURRED_FROM
  useEffect(() => {
    if (!blurred) return
    for (const [key, state] of states) {
      if (state.status !== 'loaded' || decoding.current.has(state.listed)) continue
      const { listed } = state
      decoding.current.add(listed)
      const hashes = listed.flatMap((asset) => (asset.thumbhash ? [asset.thumbhash] : []))
      void decodeThumbhashes(hashes).then(() => setDecoded((current) => new Map(current).set(key, listed)))
    }
  }, [states, blurred])

  const blocks = useMemo(() => {
    const found: Block[] = []
    for (let part = partFrom; part < partTo; part += 1) {
      const place = placed[part]
      if (!place) continue
      const low = Math.max(tileFrom, place.first)
      const high = Math.min(tileTo, place.first + place.count)
      for (let chunk = Math.floor((low - place.first) / BLOCK); place.first + chunk * BLOCK < high; chunk += 1) {
        const start = place.first + chunk * BLOCK
        found.push({
          key: `${place.key}:${chunk}`,
          part,
          from: Math.max(start, low),
          to: Math.min(start + BLOCK, high),
        })
      }
    }
    return found
  }, [placed, partFrom, partTo, tileFrom, tileTo])

  const loadedPart = (part: number) => {
    const state = states.get(placed[part]?.key ?? '')
    return state?.status === 'loaded' ? state : undefined
  }

  // Every loaded asset with its place in the grid, for the selection and the keyboard.
  const loaded = useMemo(() => {
    const ids: string[] = []
    const indexOf = new Map<string, number>()
    const byId = new Map<string, TimelineAsset>()
    for (const { key, first } of placed) {
      const state = states.get(key)
      if (state?.status !== 'loaded') continue
      state.assets.forEach((asset, local) => {
        ids.push(asset.id)
        indexOf.set(asset.id, first + local)
        byId.set(asset.id, asset)
      })
    }
    return { ids, indexOf, byId }
  }, [placed, states])
  const idAt = (index: number) => {
    const [part] = partsIn(placed, index, index + 1)
    return loadedPart(part)?.assets[index - (placed[part]?.first ?? 0)]?.id
  }

  const { selection, pick, pickAll, pickEverything, clear: clearSelection } = useSelection(loaded.ids)
  /** The parts that hold what is to be picked. */
  const partsFor = (what: Pick) => {
    if (what === 'all') return placed
    if ('month' in what) return placed.filter((part) => grid.months[part.section]?.month === what.month)
    const ends = [selection.anchor ?? what.from ?? what.to, what.to].map((id) => loaded.indexOf.get(id))
    const [start, end] = ends
    if (start === undefined || end === undefined) return []
    return placed.slice(...partsIn(placed, Math.min(start, end), Math.max(start, end) + 1))
  }
  const statusOf = ({ key }: { key: string }) => states.get(key)?.status ?? 'pending'
  const retry = (key: string) => {
    const part = parts.get(key)
    if (part) void queryClient.refetchQueries({ queryKey: timelinePartQuery(of, part).queryKey })
  }
  /** The loaded assets of a month. */
  const idsOf = (month: string) =>
    partsFor({ month }).flatMap(({ key }) => {
      const state = states.get(key)
      return state?.status === 'loaded' ? state.assets.map((asset) => asset.id) : []
    })
  const complete = placed.every((part) => statusOf(part) === 'loaded')
  // The parts shown before others were loaded to be picked; without a selection only they are kept up to date.
  const [wantedBefore, setWantedBefore] = useState<readonly string[]>()
  const {
    waiting,
    start: startPick,
    stop: stopPick,
  } = useWaitingPick<Pick>({
    stateOf: (what) => {
      const statuses = partsFor(what).map(statusOf)
      if (statuses.includes('error')) return 'failed'
      return statuses.includes('pending') ? 'pending' : 'loaded'
    },
    onWait: (what) => {
      setWantedBefore((before) => before ?? wanted)
      for (const part of partsFor(what)) if (statusOf(part) === 'error') retry(part.key)
    },
    onPick: (what) => {
      if (what === 'all') pickEverything()
      else if ('month' in what) pickAll(idsOf(what.month))
      else if (loaded.indexOf.has(what.to)) pick(what.to, true, what.from)
    },
  })
  const selectAll = () => startPick('all')
  useSelectAllKey({ grid: containerRef, enabled: buckets.length > 0, start: selectAll })
  const picked = useMemo(() => [...selection.ids], [selection.ids])
  const actionAssets = useCallback(
    (ids: readonly string[]) =>
      ids.flatMap((id) => {
        const asset = loaded.byId.get(id)
        return asset ? [{ ...asset, archived: of.view === 'archive' }] : []
      }),
    [loaded, of.view],
  )
  const selected = useMemo(() => actionAssets(picked), [actionAssets, picked])

  const { view, scope, place: atPlace, person, collection, trip } = of
  const hrefOf = useMemo(() => {
    const placeholder = '__asset__'
    const shown = { view, scope, place: atPlace, person, collection, trip }
    const { href } = router.buildLocation(timelineAssetLink(shown, placeholder))
    return (id: string) => href.replace(placeholder, encodeURIComponent(id))
  }, [router, view, scope, atPlace, person, collection, trip])
  const place = { timeline: of }
  const open = (id: string) => void navigate(tileLink(place, id))
  const persons = usePersonPhotos(of)
  const contents = useContentPhotos(of)
  const corrections = (assets: readonly ActionAsset[], onDone: () => void) => [
    ...persons.entries(assets, onDone),
    ...contents.entries(assets, onDone),
  ]
  useShortcutsOf(timelineShortcuts)

  // The keyboard: one tile is reached with Tab, the arrow keys move between tiles and scroll them into view.
  const [focusIndex, setFocusIndex] = useState<number>()
  const pendingFocus = useRef<number>(undefined)
  const focusPending = () => {
    const index = pendingFocus.current
    if (index === undefined) return
    const tile = containerRef.current?.querySelector(`a[data-index="${index}"], [data-index="${index}"] a`)
    if (tile instanceof HTMLElement) {
      focusTile(tile)
      pendingFocus.current = undefined
    }
  }
  useLayoutEffect(focusPending)
  const moveTo = (index: number) => {
    setFocusIndex(index)
    pendingFocus.current = index
    const rect = rectOf(grid, index)
    const viewTop = window.scrollY - placement.top
    if (rect.y < viewTop + placement.toolbar) {
      window.scrollTo({ top: placement.top + rect.y - placement.toolbar - metrics.gap })
    } else if (rect.y + rect.height > viewTop + window.innerHeight) {
      window.scrollTo({ top: placement.top + rect.y + rect.height - window.innerHeight + metrics.gap })
    }
    focusPending()
  }
  // A new reveal request is followed until its asset is loaded and focused.
  const [revealing, setRevealing] = useState(reveal?.id)
  const [lastReveal, setLastReveal] = useState(reveal)
  if (reveal !== lastReveal) {
    setLastReveal(reveal)
    setRevealing(reveal?.id)
  }
  // Only once the grid is measured, so the reveal scrolls to where the tile really is.
  const revealIndex = revealing === undefined || width === 0 ? undefined : loaded.indexOf.get(revealing)
  const finishReveal = (index: number) => {
    setRevealing(undefined)
    moveTo(index)
  }
  const latestFinishReveal = useRef(finishReveal)
  useLayoutEffect(() => {
    latestFinishReveal.current = finishReveal
  })
  useEffect(() => {
    if (revealIndex === undefined) return
    // The viewer's dialog gives the page its scroll position back as it closes; the reveal scrolls after that.
    const frame = requestAnimationFrame(() => latestFinishReveal.current(revealIndex))
    return () => cancelAnimationFrame(frame)
  }, [revealIndex])
  // The viewer may have shown an asset of a part the grid never loaded; its data is in the cache.
  const revealPart =
    revealing === undefined || revealIndex !== undefined
      ? undefined
      : [...parts.values()].find((part) =>
          queryClient.getQueryData(timelinePartQuery(of, part).queryKey)?.some((asset) => asset.id === revealing),
        )?.key
  if (revealPart !== undefined && !wanted.includes(revealPart) && !missing.includes(revealPart)) {
    missing.push(revealPart)
  }
  const loadedOf = (of: typeof placed) =>
    of.reduce((sum, part) => sum + (statusOf(part) === 'loaded' ? part.count : 0), 0)
  const awaited = waiting === undefined ? [] : partsFor(waiting)
  if (awaited.length > 0) {
    const pending = asked.filter((part) => statusOf(part) === 'pending').length + missing.length
    const known = new Set([...wanted, ...missing])
    const rest = awaited.map((part) => part.key).filter((key) => !known.has(key))
    missing.push(...rest.slice(0, Math.max(0, PARTS_AT_ONCE - pending)))
  }
  if (missing.length > 0) setWanted([...wanted, ...missing])
  else if (wantedBefore && waiting === undefined && selection.ids.size === 0) {
    const shown = placed.slice(partFrom, partTo).map((part) => part.key)
    setWantedBefore(undefined)
    setWanted(wanted.filter((key) => wantedBefore.includes(key) || shown.includes(key)))
  }

  // Zoom: the photo under the pointer, or the focused one, stays where it is while the tiles morph.
  const zoomBy = (step: number, anchor?: { x: number; y: number }) => {
    const next = Math.min(Math.max(level + step, 0), levels - 1)
    const container = containerRef.current
    if (next === level || !container) return
    const left = container.getBoundingClientRect().left
    const focused = focusIndex === undefined ? undefined : rectOf(grid, focusIndex)
    const point = anchor ?? {
      x: focused ? left + focused.x + focused.width / 2 : left + width / 2,
      y: focused
        ? placement.top + focused.y + focused.height / 2 - window.scrollY
        : (placement.toolbar + window.innerHeight) / 2,
    }
    const contentY = window.scrollY - placement.top + point.y
    const index = tileAt(grid, point.x - left, contentY)
    let scroll = window.scrollY
    if (index !== undefined) {
      const before = rectOf(grid, index)
      const fraction = Math.min(Math.max((contentY - before.y) / before.height, 0), 1)
      const after = rectOf(layoutAt(next), index)
      scroll = Math.max(0, placement.top + after.y + fraction * after.height - point.y)
    }
    morph.current = { from: grid, fromScroll: window.scrollY, scroll }
    chosenLevel = next
    setChosen(next)
    // The new level mounts what is on screen first; the reach around it follows with the next frame.
    setRange({ top: scroll - placement.top, bottom: scroll - placement.top + window.innerHeight })
  }
  const latestZoomBy = useRef(zoomBy)
  useLayoutEffect(() => {
    latestZoomBy.current = zoomBy
  })

  useEffect(() => {
    const container = containerRef.current
    if (!container) return
    let wheel = 0
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return
      event.preventDefault()
      wheel += event.deltaY
      while (Math.abs(wheel) >= WHEEL_STEP) {
        const step = Math.sign(wheel)
        wheel -= step * WHEEL_STEP
        latestZoomBy.current(step, { x: event.clientX, y: event.clientY })
      }
    }
    container.addEventListener('wheel', onWheel, { passive: false })
    return () => container.removeEventListener('wheel', onWheel)
  }, [])

  const touches = useRef(new Map<number, { x: number; y: number }>())
  const pinch = useRef<number>(undefined)
  const spread = () => {
    const [a, b] = [...touches.current.values()]
    return a && b ? { distance: Math.hypot(a.x - b.x, a.y - b.y), x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 } : undefined
  }
  const drag = useTileDrag({ assetOf: (element) => tileOf(element)?.id, picked })
  const onPointerDown = (event: PointerEvent) => {
    drag.onPointerDown(event)
    if (event.pointerType !== 'touch') return
    touches.current.set(event.pointerId, { x: event.clientX, y: event.clientY })
    pinch.current = spread()?.distance
  }
  const onPointerMove = (event: PointerEvent) => {
    if (!touches.current.has(event.pointerId)) return
    touches.current.set(event.pointerId, { x: event.clientX, y: event.clientY })
    const now = spread()
    if (!now || pinch.current === undefined) return
    const ratio = now.distance / pinch.current
    if (ratio >= PINCH_STEP || ratio <= 1 / PINCH_STEP) {
      zoomBy(ratio > 1 ? -1 : 1, now)
      pinch.current = now.distance
    }
  }
  const onPointerEnd = (event: PointerEvent) => {
    touches.current.delete(event.pointerId)
    pinch.current = undefined
  }

  const tileOf = (target: EventTarget) => {
    // Events of dialogs and menus arrive here through React's portals, and their parts may have a `data-index` too.
    if (!(target instanceof Element) || !containerRef.current?.contains(target)) return undefined
    const tile = target.closest<HTMLElement>('[data-index]')
    const index = tile ? Number(tile.dataset.index) : undefined
    const id = index === undefined ? undefined : idAt(index)
    return index === undefined || id === undefined ? undefined : { index, id }
  }
  const pickTile = (id: string, range: boolean) => {
    if (range) startPick({ to: id })
    else pick(id, false)
  }
  const onClick = (event: MouseEvent) => {
    const tile = tileOf(event.target)
    if (!tile || !(event.target instanceof Element)) return
    if (event.target.closest('[data-pick]')) {
      pickTile(tile.id, event.shiftKey)
      return
    }
    if (selection.ids.size > 0 || event.shiftKey) {
      event.preventDefault()
      pickTile(tile.id, event.shiftKey)
      return
    }
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.altKey) return
    event.preventDefault()
    open(tile.id)
  }
  const onKeyDown = (event: KeyboardEvent) => {
    // Keys typed into the dialogs and menus of the selection bar and the tiles are theirs.
    if (inPopup(event.target)) return
    const plain = !event.altKey && !event.ctrlKey && !event.metaKey
    if (plain && (event.key === '+' || event.key === '=' || event.key === '-')) {
      event.preventDefault()
      zoomBy(event.key === '-' ? 1 : -1)
      return
    }
    const tile = tileOf(event.target)
    if (!tile || !plain) return
    if (event.key === ' ') {
      event.preventDefault()
      pickTile(tile.id, event.shiftKey)
      return
    }
    const direction = ARROWS[event.key]
    if (!direction) return
    event.preventDefault()
    const target = neighbourOf(grid, tile.index, direction)
    const targetId = target === undefined ? undefined : idAt(target)
    if (target === undefined || targetId === undefined) return
    moveTo(target)
    if (event.shiftKey) startPick({ to: targetId, from: tile.id })
  }

  const firstLoaded = blocks.find((block) => loadedPart(block.part))?.from
  const tabbable =
    focusIndex !== undefined && blocks.some((block) => block.from <= focusIndex && focusIndex < block.to)
      ? focusIndex
      : firstLoaded

  const monthAtScroll = useCallback(
    (scroll: number) => {
      // The oldest months cannot scroll up to the header; the end of the page stands for the oldest.
      if (scroll + window.innerHeight >= document.documentElement.scrollHeight - 1) return buckets.length - 1
      return Math.max(0, monthAt(grid, scroll - placement.top + placement.toolbar + 1))
    },
    [grid, buckets.length, placement.top, placement.toolbar],
  )
  const current = useSyncExternalStore(subscribeScroll, () => monthAtScroll(window.scrollY))
  const scrollOf = useCallback(
    (bucket: number) => {
      const month = grid.months[bucket]
      return month && bucket > 0 ? placement.top + month.rowsTop - placement.toolbar : 0
    },
    [grid, placement.top, placement.toolbar],
  )
  const jump = (bucket: number) => window.scrollTo({ top: scrollOf(bucket) })
  const scrubbable = buckets.length > 1 && grid.height > 2 * window.innerHeight

  const [headingFrom, headingTo] = metrics.sections ? [rangeFrom, rangeTo] : [0, 0]
  const headings = []
  for (let index = headingFrom; index < headingTo; index += 1) {
    const section = grid.months[index]
    const bucket = buckets[index]
    if (!section || !bucket) continue
    headings.push(
      <div
        key={section.month}
        data-heading={index}
        className="group/month absolute inset-x-0 flex origin-top-left items-end justify-between gap-2 px-3 pb-2 md:px-4"
        style={{ top: section.top, height: metrics.headingHeight }}
      >
        <div className="min-w-0">
          <h2 className="truncate text-headline md:text-title">{monthTitle(section.month, of)}</h2>
          <p className="truncate text-sm text-muted-foreground">{monthDetail(bucket, of.place === undefined)}</p>
        </div>
        <MonthPick
          month={section.month}
          ids={idsOf(section.month)}
          count={section.count}
          picked={selection.ids}
          active={selection.ids.size > 0}
          onPick={() => startPick({ month: section.month })}
        />
      </div>,
    )
  }
  const errors = []
  for (const { key, first, count } of placed.slice(partFrom, partTo)) {
    if (states.get(key)?.status !== 'error') continue
    const { y } = rectOf(grid, first)
    const last = rectOf(grid, first + count - 1)
    errors.push(
      // As tall as the part, whose beginning may be far up, so that the message stays in view.
      <div
        key={key}
        className="pointer-events-none absolute inset-x-3 z-[1] md:inset-x-4"
        style={{ top: y, height: last.y + last.height - y }}
      >
        <div className="pointer-events-auto sticky" style={{ top: placement.toolbar + metrics.gap }}>
          <ActionAlert
            variant="destructive"
            action={
              <Button variant="outline" size="sm" onClick={() => retry(key)}>
                {m.error_retry()}
              </Button>
            }
          >
            <AlertDescription>{m.timeline_part_error()}</AlertDescription>
          </ActionAlert>
        </div>
      </div>,
    )
  }

  return (
    <TileContextMenu
      assetOf={(element) => tileOf(element)?.id}
      order={loaded.ids}
      picked={picked}
      menu={(target) => (
        <AssetMenu
          target={target}
          assets={actionAssets(target.ids)}
          stacks={of}
          place={place}
          onOpen={() => open(target.id)}
          onClear={clearSelection}
          here={corrections(actionAssets(target.ids), () => {
            if (target.selection) clearSelection()
          })}
        />
      )}
    >
      <div
        ref={containerRef}
        className="relative -mx-3 touch-pan-y [overflow-anchor:none] md:-mx-4"
        style={{ height: width > 0 ? grid.height : undefined }}
        onClick={onClick}
        onKeyDown={onKeyDown}
        onFocus={(event) => {
          const tile = tileOf(event.target)
          if (tile) setFocusIndex(tile.index)
        }}
        onPointerDown={onPointerDown}
        onDragStart={drag.onDragStart}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerEnd}
        onPointerCancel={onPointerEnd}
      >
        {scrubbable && (
          // At the right edge, over the photos as in the desktop app; it begins 12 pixels below the header.
          <div className="pointer-events-none absolute inset-y-0 -right-1 z-[6] w-6 md:-right-2 md:w-10">
            <div className="pointer-events-auto sticky top-16 h-[calc(100svh-4rem)] pt-3 pb-6">
              <TimelineScrubber
                buckets={buckets}
                current={current}
                onJump={jump}
                scrollOf={scrollOf}
                monthAt={monthAtScroll}
              />
            </div>
          </div>
        )}
        {waiting !== undefined ? (
          <WaitingBar loaded={loadedOf(awaited)} onStop={stopPick} />
        ) : (
          <SelectAllContext value={{ start: selectAll, done: complete && picked.length === loaded.ids.length }}>
            {selected.length > 0 && (
              <GridSelectionBar
                assets={selected}
                stacks={of}
                place={place}
                onClear={clearSelection}
                here={corrections(selected, clearSelection)}
              />
            )}
          </SelectAllContext>
        )}
        {width > 0 && (
          <div className="absolute inset-0 [contain:layout_style]">
            {headings}
            {blocks.map((block) => {
              const place = placed[block.part]
              const part = loadedPart(block.part)
              const placeholders = blurred && part !== undefined && decoded.get(place?.key ?? '') === part.listed
              return (
                <GridBlock
                  key={block.key}
                  grid={grid}
                  from={block.from}
                  to={block.to}
                  first={place?.first ?? 0}
                  assets={part?.assets}
                  placeholders={placeholders}
                  picked={selection.ids}
                  picking={selection.ids.size > 0}
                  tabbable={
                    tabbable !== undefined && block.from <= tabbable && tabbable < block.to ? tabbable : undefined
                  }
                  sharedLibraryId={sharedLibraryId}
                  hrefOf={hrefOf}
                />
              )
            })}
            {errors}
          </div>
        )}
        {slots.title &&
          createPortal(<HeaderTitle grid={grid} of={of} buckets={buckets} placement={placement} />, slots.title)}
        <HeaderActions>
          <ZoomControls level={level} levels={levels} onZoom={(step) => zoomBy(step)} />
          {showsEverything(of) && <TimelineOrderMenu />}
        </HeaderActions>
      </div>
      {persons.dialogs}
      <GridSlideshow of={place} grid={containerRef} enabled={selection.ids.size === 0} />
    </TileContextMenu>
  )
}

const morphs = new WeakMap<Element, Animation>()

/** The duration and easing of the morph, from the design tokens. */
function morphTiming(): KeyframeAnimationOptions {
  return { duration: durationToken('--duration-morph'), easing: easingToken('--ease-standard') }
}

/**
 * Starts the tiles and headings on screen where they were in the grid before and lets them glide to where they are
 * now. Those that come from far off screen fade in instead. Only transform and opacity change, with fixed values, so
 * the compositor runs the animation without styling the page in each frame.
 */
function animateMorph(container: HTMLElement | null, morph: Morph, grid: Grid, top: number, scroll: number) {
  if (!container || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
  const timing = morphTiming()
  const height = window.innerHeight
  for (const element of container.querySelectorAll<HTMLElement>('[data-index], [data-heading]')) {
    const heading = element.dataset.heading
    let from
    let to
    if (heading === undefined) {
      const index = Number(element.dataset.index)
      from = rectOf(morph.from, index)
      to = rectOf(grid, index)
    } else {
      const month = Number(heading)
      const before = morph.from.months[month]
      const after = grid.months[month]
      if (!before || !after) continue
      from = { x: 0, y: morph.from.metrics.sections ? before.top : before.rowsTop, width: 1, height: 1 }
      to = { x: 0, y: after.top, width: 1, height: 1 }
    }
    const fromY = from.y + top - morph.fromScroll
    const toY = to.y + top - scroll
    if (toY > height || toY + to.height < 0) continue
    morphs.get(element)?.cancel()
    const start =
      Math.abs(fromY - toY) > 1.5 * height || (heading !== undefined && !morph.from.metrics.sections)
        ? { opacity: 0 }
        : {
            transform: `translate(${from.x - to.x}px, ${fromY - toY}px)${
              heading === undefined ? ` scale(${from.width / to.width}, ${from.height / to.height})` : ''
            }`,
          }
    morphs.set(element, element.animate([start, {}], timing))
  }
}

/** Picks every asset of a month, or puts them back. */
function MonthPick({
  month,
  ids,
  count,
  picked,
  active,
  onPick,
}: {
  month: string
  /** Its assets, as far as they are loaded. */
  ids: readonly string[]
  /** How many it has. */
  count: number
  picked: ReadonlySet<string>
  /** Some asset is picked, so the control shows without hovering. */
  active: boolean
  onPick: () => void
}) {
  const all = count > 0 && ids.length === count && ids.every((id) => picked.has(id))
  const label = all
    ? m.timeline_deselect_month({ month: formatMonth(month) })
    : m.timeline_select_month({ month: formatMonth(month) })
  return (
    <IconButton
      label={label}
      aria-pressed={all}
      disabled={count === 0}
      onClick={onPick}
      className={cn(
        'shrink-0 rounded-full text-muted-foreground opacity-0 group-hover/month:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100',
        (active || all) && 'opacity-100',
        all && 'text-primary',
      )}
    >
      {all ? <CircleCheckIcon /> : <CircleIcon />}
    </IconButton>
  )
}
