import { type ReactNode, useEffect, useRef, useState } from 'react'

import { ContextMenu, ContextMenuTrigger } from '@/components/ui/context-menu'
import { isMenuKey, openContextMenu } from '@/lib/context-menu'

/** What a tile's context menu acts on. */
export interface MenuTarget {
  /** The asset whose tile was right-clicked. */
  id: string
  /** The selection when that asset is part of it, else the asset alone. */
  ids: readonly string[]
  /** Whether `ids` are the selection. */
  selection: boolean
}

/** The tile a menu was opened on, with the order of the tiles then, to find a neighbour once it is gone. */
interface Anchor {
  id: string
  order: readonly string[]
}

const POPUPS = '[role="menu"], [role="dialog"], [role="alertdialog"]'
const inPopup = (target: EventTarget | null) => target instanceof Element && target.closest(POPUPS) !== null

/**
 * One context menu for all tiles of a grid, opened by a right click, a long press or the keyboard on a tile. Anywhere
 * else in the grid the browser's own menu stays. `menu` renders the menu's content for a target; it stays mounted
 * after the menu closes, so the dialogs it opens outlive it.
 *
 * When the menu, a dialog it opened or the tile itself goes away and leaves the focus nowhere, the focus returns to
 * the tile, or to the next one still there, or the one before, so the keyboard goes on where it was.
 */
export function TileContextMenu({
  assetOf,
  picked,
  menu,
  children,
}: {
  /** The asset whose tile holds `element`. */
  assetOf: (element: Element) => string | undefined
  picked: readonly string[]
  menu: (target: MenuTarget) => ReactNode
  children: ReactNode
}) {
  const [target, setTarget] = useState<MenuTarget>()
  const [anchor, setAnchor] = useState<Anchor>()
  const trigger = useRef<HTMLDivElement>(null)
  const assetAt = (element: EventTarget | null) => (element instanceof Element ? assetOf(element) : undefined)

  useEffect(() => {
    const root = trigger.current
    if (!anchor || !root) return
    const tile = (id: string) => root.querySelector<HTMLElement>(`[data-asset-id="${CSS.escape(id)}"]`)
    const restore = () => {
      if (document.activeElement !== null && document.activeElement !== document.body) return
      const at = anchor.order.indexOf(anchor.id)
      const candidates = [anchor.id, ...anchor.order.slice(at + 1), ...anchor.order.slice(0, Math.max(at, 0)).reverse()]
      for (const id of candidates) {
        const element = tile(id)
        if (element) return element.focus({ preventScroll: true })
      }
    }
    // Focus elsewhere, or a press outside the menu and its dialogs, is the user moving on.
    const release = (event: Event) => {
      if (inPopup(event.target) || event.target === tile(anchor.id)) return
      setAnchor(undefined)
    }
    const observer = new MutationObserver(restore)
    observer.observe(document.body, { childList: true, subtree: true })
    document.addEventListener('focusin', release)
    document.addEventListener('pointerdown', release, true)
    return () => {
      observer.disconnect()
      document.removeEventListener('focusin', release)
      document.removeEventListener('pointerdown', release, true)
    }
  }, [anchor])

  return (
    <ContextMenu
      onOpenChange={(open, details) => {
        if (!open) return
        const id = assetAt(details.event.target)
        if (id === undefined) {
          details.cancel()
          return
        }
        setTarget(picked.includes(id) ? { id, ids: picked, selection: true } : { id, ids: [id], selection: false })
        const tiles = trigger.current?.querySelectorAll<HTMLElement>('[data-asset-id]') ?? []
        setAnchor({ id, order: [...tiles].flatMap((tile) => tile.dataset.assetId ?? []) })
      }}
    >
      <ContextMenuTrigger
        ref={trigger}
        className="contents"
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
          if (!isMenuKey(event) || !(event.target instanceof Element) || assetAt(event.target) === undefined) return
          event.preventDefault()
          openContextMenu(event.target)
        }}
      >
        {children}
      </ContextMenuTrigger>
      {target && menu(target)}
    </ContextMenu>
  )
}
