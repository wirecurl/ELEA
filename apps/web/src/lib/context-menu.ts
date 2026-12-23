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

export const inField = (target: EventTarget | null) =>
  target instanceof Element && target.closest('input, textarea, [contenteditable]') !== null

/** Whether the user selected text at `target`, for which browsers offer to copy it. */
export function inSelectedText(target: EventTarget | null): boolean {
  const selection = document.getSelection()
  if (!(target instanceof Node) || !selection || selection.isCollapsed) return false
  return selection.getRangeAt(0).intersectsNode(target)
}

/** Whether a finger opened the menu: held until the timer of the menu or that of the browser. */
export const isTouch = (event: Event) =>
  event.type.startsWith('touch') || (event instanceof PointerEvent && event.pointerType === 'touch')

/**
 * Lifting the finger of a long press may send the events of a click, which must neither open what is under it, pick an
 * item of the menu that has come up there nor take the focus from that menu.
 */
export function swallowLift() {
  const listening = new AbortController()
  const options = { capture: true, signal: listening.signal }
  const stop = () => listening.abort()
  document.addEventListener('mousedown', (event) => event.preventDefault(), options)
  document.addEventListener(
    'click',
    (event) => {
      stop()
      event.preventDefault()
      event.stopPropagation()
    },
    options,
  )
  document.addEventListener('pointerdown', stop, options)
  document.addEventListener('keydown', stop, options)
}
