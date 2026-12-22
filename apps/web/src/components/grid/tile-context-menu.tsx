import { type ReactNode, useState } from 'react'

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

/**
 * One context menu for all tiles of a grid, opened by a right click, a long press or the keyboard on a tile. Anywhere
 * else in the grid the browser's own menu stays. `menu` renders the menu's content for a target; it stays mounted
 * after the menu closes, so the dialogs it opens outlive it.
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
  const assetAt = (element: EventTarget | null) => (element instanceof Element ? assetOf(element) : undefined)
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
      }}
    >
      <ContextMenuTrigger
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
