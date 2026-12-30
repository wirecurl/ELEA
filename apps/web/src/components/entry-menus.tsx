import { EllipsisIcon, type LucideIcon } from 'lucide-react'
import { type ReactElement, type ReactNode, type SyntheticEvent, useRef, useState } from 'react'

import { IconButton } from '@/components/icon-button'
import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from '@/components/ui/context-menu'
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { inField, inSelectedText, isMenuKey, isTouch, openContextMenu, swallowLift } from '@/lib/context-menu'
import { entriesOf, type EntryGroups } from '@/lib/entries'

/** A button with what can be done with something, or with the ways to add something. */
export function EntryMenu({
  label,
  icon: Icon = EllipsisIcon,
  groups,
  className,
}: {
  label: string
  icon?: LucideIcon
  groups: EntryGroups
  className?: string
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<IconButton label={label} className={className} />}>
        <Icon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className={MENU_WIDTH}>
        <MenuEntries kind="dropdown" groups={groups} />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** Whether the event is of the element itself, not of a menu or dialog in it, which React lets events bubble out of. */
const isOwn = ({ currentTarget, target }: SyntheticEvent<Element>) =>
  target instanceof Node && currentTarget.contains(target)

/**
 * The same by a right click, a long press or the menu key on `render`, the element that holds `children` unless it brings
 * its own.
 */
export function EntryContextMenu({
  groups,
  render,
  children,
}: {
  groups: EntryGroups
  render: ReactElement
  children?: ReactNode
}) {
  const filled = groups.some((group) => entriesOf(group).length > 0)
  return (
    <ObjectContextMenu render={render} menu={filled && <MenuEntries kind="context" groups={groups} />}>
      {children}
    </ObjectContextMenu>
  )
}

/**
 * Opens the items of `menu` by a right click, a long press or the menu key on `render`. In a field, over selected text
 * and without a menu, that of the browser stays.
 */
export function ObjectContextMenu({
  menu,
  render,
  children,
}: {
  menu: ReactNode
  render: ReactElement
  children?: ReactNode
}) {
  // Asked as the button goes down: a Mac selects the word under the pointer before it opens the menu.
  const overSelection = useRef(false)
  // The press that closes the menu would close the dialog as well. Elsewhere a right click may go on to the next menu.
  const [inDialog, setInDialog] = useState(false)
  return (
    <ContextMenu
      disabled={!menu}
      onOpenChange={(open, { event }) => {
        if (!open) return
        setInDialog(event.target instanceof Element && event.target.closest('[role="dialog"]') !== null)
        if (isTouch(event)) swallowLift()
      }}
    >
      <ContextMenuTrigger
        render={render}
        // A long press opens the menu instead of selecting the text.
        className="select-auto pointer-coarse:select-none"
        onPointerDown={(event) => {
          overSelection.current = event.pointerType === 'mouse' && inSelectedText(event.target)
        }}
        onContextMenu={(event) => {
          const forBrowser = overSelection.current || inField(event.target)
          overSelection.current = false
          if (isOwn(event) && !forBrowser) return
          event.preventBaseUIHandler()
          // Kept from the trigger's listener on the document too, and from a menu around this one.
          if (isOwn(event)) event.stopPropagation()
        }}
        onTouchStart={(event) => {
          if (!isOwn(event) || inField(event.target)) event.preventBaseUIHandler()
        }}
        onKeyDown={(event) => {
          if (event.defaultPrevented || !isOwn(event) || !isMenuKey(event) || inField(event.target)) return
          event.preventDefault()
          if (event.target instanceof Element) openContextMenu(event.target)
        }}
      >
        {children}
      </ContextMenuTrigger>
      <ContextMenuContent className={MENU_WIDTH} backdrop={inDialog}>
        {menu}
      </ContextMenuContent>
    </ContextMenu>
  )
}
