import { type KeyboardEvent, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { flushSync } from 'react-dom'

import { ContextMenu, ContextMenuTrigger } from '@/components/ui/context-menu'
import { inPopup, isMenuKey, isTouch, openContextMenu, swallowLift } from '@/lib/context-menu'

import { focusTile } from './focus-tile'
import { type MenuKeys, MenuKeysContext } from './menu-keys'

/** What a tile's context menu acts on. */
export interface MenuTarget {
  /** The asset whose tile was right-clicked. */
  id: string
  /** The selection when that asset is part of it, else the asset alone. */
  ids: readonly string[]
  /** Whether `ids` are the selection. */
  selection: boolean
}

/** The keys that may be a shortcut of a tile's menu; the others are the grid's or the browser's. */
const mayBeShortcut = (event: KeyboardEvent) =>
  !event.altKey && (event.ctrlKey || event.metaKey ? /^[cv]$/i.test(event.key) : /^([a-z0-5]|delete)$/i.test(event.key))

/** The tile the keyboard is to go on from, with the order of the grid then, to find a neighbour once it is gone. */
interface Anchor {
  id: string
  order: readonly string[]
}

/**
 * One context menu for all tiles of a grid, opened by a right click, a long press or the keyboard on a tile. Anywhere
 * else in the grid the browser's own menu stays. `menu` renders the menu's content for a target; it stays mounted
 * after the menu closes, so the dialogs it opens outlive it. While nothing is picked, the menu's shortcuts act on the
 * focused tile.
 *
 * When the menu, the bar of the selection, a dialog of theirs or the tile itself goes away and leaves the focus nowhere,
 * the focus returns to the tile, or to the next one still there, or the one before, so the keyboard goes on where it
 * was. A selection goes on from the tile focused last, or without one from its first.
 */
export function TileContextMenu({
  assetOf,
  order,
  picked,
  menu,
  children,
}: {
  /** The asset whose tile holds `element`. */
  assetOf: (element: Element) => string | undefined
  /** Every asset the grid holds, also those whose tiles are not rendered. */
  order: readonly string[]
  picked: readonly string[]
  menu: (target: MenuTarget) => ReactNode
  children: ReactNode
}) {
  const [target, setTarget] = useState<MenuTarget>()
  const [anchor, setAnchor] = useState<Anchor>()
  const trigger = useRef<HTMLDivElement>(null)
  const keys = useRef<MenuKeys>(null)
  const assetAt = (element: EventTarget | null) => (element instanceof Element ? assetOf(element) : undefined)

  const picking = picked.length > 0
  const latest = useRef({ assetAt, picked })
  useLayoutEffect(() => {
    latest.current = { assetAt, picked }
  })

  useEffect(() => {
    if (!picking) return
    const { assetAt, picked } = latest.current
    const focused = assetAt(document.activeElement)
    const [first] = picked
    setAnchor((current) => {
      if (focused !== undefined) return { id: focused, order }
      return current ?? (first === undefined ? undefined : { id: first, order })
    })
  }, [picking, order])

  useEffect(() => {
    const root = trigger.current
    if (!anchor || !root) return
    const left = new Set(order)
    const at = anchor.order.indexOf(anchor.id)
    const neighbours = left.has(anchor.id)
      ? []
      : [...anchor.order.slice(at + 1), ...anchor.order.slice(0, Math.max(at, 0)).reverse()].filter((id) =>
          left.has(id),
        )
    const nearest = () => {
      // Merely scrolled out of view, the tile keeps its place.
      if (left.has(anchor.id)) return root.querySelector<HTMLElement>(`[data-asset-id="${CSS.escape(anchor.id)}"]`)
      const tiles = new Map(
        [...root.querySelectorAll<HTMLElement>('[data-asset-id]')].map((tile) => [tile.dataset.assetId, tile]),
      )
      const id = neighbours.find((neighbour) => tiles.has(neighbour))
      return id === undefined ? undefined : tiles.get(id)
    }
    const restore = () => {
      if (document.activeElement !== null && document.activeElement !== document.body) return
      const tile = nearest()
      if (tile) focusTile(tile)
    }
    // Focus elsewhere, or a press outside the menu and its dialogs, is the user moving on, unless tiles are picked.
    const moveOn = (event: Event) => {
      if (inPopup(event.target)) return
      const id = latest.current.assetAt(event.target)
      if (id === anchor.id) return
      if (!picking) setAnchor(undefined)
      else if (id !== undefined) setAnchor({ id, order })
    }
    const observer = new MutationObserver(restore)
    observer.observe(document.body, { childList: true, subtree: true })
    document.addEventListener('focusin', moveOn)
    document.addEventListener('pointerdown', moveOn, true)
    // The tile may have gone with the very change that led here. Only now, so the focus given back counts as moving on.
    restore()
    return () => {
      observer.disconnect()
      document.removeEventListener('focusin', moveOn)
      document.removeEventListener('pointerdown', moveOn, true)
    }
  }, [anchor, order, picking])

  const aim = (id: string) => {
    setTarget(picked.includes(id) ? { id, ids: picked, selection: true } : { id, ids: [id], selection: false })
    setAnchor({ id, order })
  }

  return (
    <ContextMenu
      onOpenChange={(open, details) => {
        if (!open) return
        const id = assetAt(details.event.target)
        if (id === undefined) {
          details.cancel()
          return
        }
        if (isTouch(details.event)) swallowLift()
        aim(id)
      }}
    >
      <ContextMenuTrigger
        ref={trigger}
        // The trigger's select-none would reach the headings and notes of the whole grid; the tiles set it themselves.
        className="contents select-auto"
        onContextMenu={(event) => {
          if (assetAt(event.target) !== undefined) return
          // Kept from the trigger and from its listener on the document, so the browser shows its own menu.
          event.preventBaseUIHandler()
          event.stopPropagation()
        }}
        onTouchStart={(event) => {
          if (assetAt(event.target) === undefined) event.preventBaseUIHandler()
        }}
        onKeyDown={(event) => {
          const id = assetAt(event.target)
          if (id === undefined || !(event.target instanceof Element)) return
          if (isMenuKey(event)) {
            event.preventDefault()
            openContextMenu(event.target)
          } else if (picked.length === 0 && mayBeShortcut(event)) {
            // The menu knows its shortcuts once it is made for this tile.
            flushSync(() => aim(id))
            if (keys.current?.(event)) event.preventDefault()
          }
        }}
      >
        {children}
      </ContextMenuTrigger>
      <MenuKeysContext value={keys}>{target && menu(target)}</MenuKeysContext>
    </ContextMenu>
  )
}
