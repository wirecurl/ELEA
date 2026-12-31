import type { InfiniteQueryObserverResult } from '@tanstack/react-query'
import { useWindowVirtualizer } from '@tanstack/react-virtual'
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'

import { WaitingBar } from '@/components/selection/select-all'
import { GridSlideshow } from '@/components/slideshow/grid-slideshow'
import type { RevealRequest } from '@/components/timeline/reveal'
import { Tile, type TileNote, type TileOpen } from '@/components/timeline/tile'
import { SelectAllContext, useSelectAllKey } from '@/hooks/use-select-all'
import { useSelection } from '@/hooks/use-selection'
import { type ShortcutsOf, useShortcutsOf } from '@/hooks/use-shortcuts'
import { useWaitingPick } from '@/hooks/use-waiting-pick'
import { inDrawnShape, useDrawnEdits } from '@/lib/drawn-edits'
import { flatLayout, type GridAsset, largeMetricsFor, metricsFor, type Sections } from '@/lib/timeline/layout'

import { assetGridShortcuts, tileShortcuts } from './grid-shortcuts'
import { type MenuTarget, TileContextMenu } from './tile-context-menu'
import { useTileDrag } from './use-tile-drag'
import { useGridKeys } from './use-grid-keys'

/** What a grid or viewer needs of the query that loads its assets in pages. */
export type AssetPages = Pick<InfiniteQueryObserverResult, 'hasNextPage' | 'isFetchingNextPage' | 'fetchNextPage'>

/**
 * A list of assets, such as an album or the trash, in justified rows without months. It asks for the next of its
 * `pages` once its end comes into view. Picked assets get the bar `selectionBar` makes for their ids, in grid order;
 * without it nothing can be picked. `menu` makes the context menu of a tile, given a way to clear the selection.
 * `draggable` lets tiles be dragged onto albums, all of them or those it says. `sections` breaks the list into parts,
 * each under the `header` made for its first asset, which is given a way to pick assets, or to put them back.
 */
export function AssetGrid<A extends GridAsset>({
  assets: listed,
  open,
  pages: { hasNextPage, isFetchingNextPage, fetchNextPage },
  note,
  selectionBar,
  menu,
  draggable = false,
  reveal,
  large = false,
  sections,
  header,
  shortcuts = open ? assetGridShortcuts : tileShortcuts,
}: {
  assets: readonly A[]
  /** Without it, a click picks a tile. */
  open?: TileOpen
  pages: AssetPages
  /** A line at the foot of a tile. */
  note?: (asset: A) => TileNote | undefined
  selectionBar?: (ids: readonly string[], clear: () => void) => ReactNode
  menu?: (target: MenuTarget, clear: () => void) => ReactNode
  draggable?: boolean | ((id: string) => boolean)
  reveal?: RevealRequest
  /** Shows larger tiles. */
  large?: boolean
  sections?: Sections<A>
  header?: (first: A, pickAll: (ids: readonly string[]) => void) => ReactNode
  /** What the keys do here, for their overview. */
  shortcuts?: ShortcutsOf
}) {
  const containerRef = useRef<HTMLDivElement>(null)
  useShortcutsOf(shortcuts)
  const [geometry, setGeometry] = useState({ width: 0, top: 0 })
  useLayoutEffect(() => {
    const container = containerRef.current
    if (!container) return
    const update = () => {
      const next = { width: container.clientWidth, top: container.getBoundingClientRect().top + window.scrollY }
      setGeometry((previous) => (previous.width === next.width && previous.top === next.top ? previous : next))
    }
    update()
    const observer = new ResizeObserver(update)
    observer.observe(container)
    return () => observer.disconnect()
  }, [])

  const drawn = useDrawnEdits()
  const assets = useMemo(() => inDrawnShape(listed, drawn), [listed, drawn])
  const metrics = useMemo(
    () => (large ? largeMetricsFor(geometry.width) : metricsFor(geometry.width)),
    [geometry.width, large],
  )
  const grid = useMemo(
    () => flatLayout(geometry.width > 0 ? assets : [], metrics, sections),
    [assets, metrics, geometry.width, sections],
  )
  const order = useMemo(() => assets.map((asset) => asset.id), [assets])
  const { selection, pick, pickAll, pickEverything, clear } = useSelection(order)
  const { waiting, start, stop } = useWaitingPick<'all'>({
    stateOf: () => (hasNextPage ? 'pending' : 'loaded'),
    onPick: pickEverything,
  })
  const selectAll = () => start('all')
  useSelectAllKey({
    grid: containerRef,
    enabled: selectionBar !== undefined && order.length > 0,
    start: selectAll,
  })

  // The app does not use the React Compiler, and the virtualizer is read afresh on every render.
  // oxlint-disable-next-line react/incompatible-library
  const virtualizer = useWindowVirtualizer({
    count: grid.items.length,
    estimateSize: useCallback((index: number) => grid.items[index]?.size ?? 0, [grid]),
    getItemKey: useCallback((index: number) => grid.items[index]?.key ?? index, [grid]),
    overscan: 3,
    scrollMargin: geometry.top,
  })
  const virtualItems = virtualizer.getVirtualItems()

  const atEnd = virtualItems.at(-1)?.index === grid.items.length - 1
  useEffect(() => {
    if ((atEnd || waiting) && hasNextPage && !isFetchingNextPage) void fetchNextPage({ cancelRefetch: false })
    // A page may arrive before its loading was ever rendered; only `listed` tells then that the next one is due.
  }, [atEnd, waiting, listed, hasNextPage, isFetchingNextPage, fetchNextPage])

  const keys = useGridKeys({ grid, virtualizer, container: containerRef, reveal, pick })
  const picked = order.filter((id) => selection.ids.has(id))
  const assetOf = (element: Element) => {
    const tile = element.closest<HTMLElement>('[data-tile]')
    return tile && containerRef.current?.contains(tile) ? tile.dataset.tile : undefined
  }
  const drag = useTileDrag({ assetOf, picked, carries: typeof draggable === 'function' ? draggable : undefined })

  const content = (
    <div
      ref={containerRef}
      className="relative -mx-3 md:-mx-4"
      style={{ height: virtualizer.getTotalSize() }}
      onPointerDown={draggable ? drag.onPointerDown : undefined}
      onDragStart={draggable ? drag.onDragStart : undefined}
    >
      {waiting ? (
        <WaitingBar loaded={order.length} onStop={stop} />
      ) : (
        <SelectAllContext value={{ start: selectAll, done: !hasNextPage && picked.length === order.length }}>
          {selectionBar && picked.length > 0 && selectionBar(picked, clear)}
        </SelectAllContext>
      )}
      {open && !('guests' in open) && !('hidden' in open) && (
        <GridSlideshow of={open} grid={containerRef} enabled={picked.length === 0} />
      )}
      {virtualItems.map((virtualItem) => {
        const item = grid.items[virtualItem.index]
        if (!item) return null
        const { above = 0, row } = item
        const first = row.tiles[0]?.asset
        return (
          <div
            key={virtualItem.key}
            className="absolute top-0 left-0 w-full"
            style={{ height: above + row.height, transform: `translateY(${virtualItem.start - geometry.top}px)` }}
          >
            {above > 0 && first && <div style={{ height: above }}>{header?.(first, pickAll)}</div>}
            <div className="relative" style={{ height: row.height }}>
              {row.tiles.map((tile) => (
                <Tile
                  key={tile.asset.id}
                  asset={tile.asset}
                  x={tile.x}
                  width={tile.width}
                  height={row.height}
                  open={open}
                  pick={
                    selectionBar && {
                      selected: selection.ids.has(tile.asset.id),
                      active: selection.ids.size > 0,
                      onPick: (range) => pick(tile.asset.id, range),
                    }
                  }
                  focusable={tile.asset.id === keys.tabbable}
                  onFocus={keys.onFocus(tile.asset.id)}
                  onKeyDown={keys.onKeyDown(tile.asset.id)}
                  note={note?.(tile.asset)}
                />
              ))}
            </div>
          </div>
        )
      })}
    </div>
  )
  if (!menu) return content
  return (
    <TileContextMenu assetOf={assetOf} order={order} picked={picked} menu={(target) => menu(target, clear)}>
      {content}
    </TileContextMenu>
  )
}
