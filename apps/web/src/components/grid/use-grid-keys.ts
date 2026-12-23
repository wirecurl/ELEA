import type { Virtualizer } from '@tanstack/react-virtual'
import { type KeyboardEvent, type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import type { RevealRequest } from '@/components/timeline/reveal'
import { type Direction, type GridAsset, type Layout, neighbour } from '@/lib/timeline/layout'

import { focusTile } from './focus-tile'

const ARROWS: Partial<Record<string, Direction>> = {
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ArrowUp: 'up',
  ArrowDown: 'down',
}

/**
 * The keyboard in a virtual grid of tiles: one tile is reached with Tab, the arrow keys move between tiles, scrolling
 * them into view, and Space picks the focused one. With Shift, Space and the arrow keys pick a range. A new `reveal`
 * focuses its tile.
 */
export function useGridKeys({
  grid,
  virtualizer,
  container,
  reveal,
  pick,
}: {
  grid: Layout<GridAsset>
  virtualizer: Virtualizer<Window, Element>
  container: RefObject<HTMLElement | null>
  reveal?: RevealRequest
  pick: (id: string, range: boolean, from?: string) => void
}) {
  const [focusId, setFocusId] = useState<string>()
  // A tile to focus once it is rendered; moving to a row out of view scrolls there first.
  const pendingFocus = useRef<string>(undefined)
  const focusPending = useCallback(() => {
    const id = pendingFocus.current
    const tile = id && container.current?.querySelector(`[data-asset-id="${CSS.escape(id)}"]`)
    if (tile instanceof HTMLElement) {
      focusTile(tile)
      pendingFocus.current = undefined
    }
  }, [container])
  const moveTo = useCallback(
    (id: string) => {
      const position = grid.positions.get(id)
      if (!position) return
      setFocusId(id)
      pendingFocus.current = id
      virtualizer.scrollToIndex(position.item, { align: 'auto' })
      focusPending()
    },
    [grid, virtualizer, focusPending],
  )
  useLayoutEffect(focusPending)
  // Only a new request reveals; the layout changing under it does not.
  const latestMoveTo = useRef(moveTo)
  useLayoutEffect(() => {
    latestMoveTo.current = moveTo
  })
  useEffect(() => {
    if (reveal) latestMoveTo.current(reveal.id)
  }, [reveal])

  const onKeyDown = (id: string) => (event: KeyboardEvent) => {
    if (event.key === ' ' && !event.altKey && !event.ctrlKey && !event.metaKey) {
      event.preventDefault()
      pick(id, event.shiftKey)
      return
    }
    const direction = ARROWS[event.key]
    if (!direction || event.altKey || event.ctrlKey || event.metaKey) return
    event.preventDefault()
    const target = neighbour(grid, id, direction)
    if (!target) return
    moveTo(target)
    if (event.shiftKey) pick(target, true, id)
  }

  const rendered = virtualizer.getVirtualItems().flatMap(({ index }) => {
    const item = grid.items[index]
    return item ? item.row.tiles.map((tile) => tile.asset.id) : []
  })
  const tabbable = focusId && rendered.includes(focusId) ? focusId : rendered[0]

  return { tabbable, onFocus: (id: string) => () => setFocusId(id), onKeyDown }
}
