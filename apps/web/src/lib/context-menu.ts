import type { KeyboardEvent } from 'react'

/** Whether the event target lies in a menu or a dialog, which React portals let events bubble out of. */
export const inPopup = (target: EventTarget | null) =>
  target instanceof Element && target.closest('[role="menu"], [role="dialog"], [role="alertdialog"]') !== null

/** The keys that open a context menu from the keyboard: the context menu key and Shift+F10. */
export const isMenuKey = (event: KeyboardEvent) =>
  !event.altKey &&
  !event.ctrlKey &&
  !event.metaKey &&
  (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10'))

/**
 * Opens the context menu of `element` as a right click in its middle would. Browsers place the one the keyboard
 * opens at the pointer or the page's corner, away from the focused element.
 */
export function openContextMenu(element: Element) {
  const { left, top, width, height } = element.getBoundingClientRect()
  element.dispatchEvent(
    new MouseEvent('contextmenu', {
      bubbles: true,
      cancelable: true,
      button: 2,
      clientX: left + width / 2,
      clientY: top + height / 2,
    }),
  )
}
