import type { KeyboardEvent, MouseEvent, PointerEvent } from 'react'

const isPress = (event: KeyboardEvent) => event.key === ' ' || event.key === 'Enter'

/** Props of a button that does something for as long as it is held, with the pointer or with Space or Enter. */
export function useHold(held: boolean, onHold: (held: boolean) => void) {
  const release = () => {
    if (held) onHold(false)
  }
  return {
    'aria-pressed': held,
    onPointerDown: (event: PointerEvent) => {
      if (event.button === 0) onHold(true)
    },
    onPointerUp: release,
    onPointerLeave: release,
    onPointerCancel: release,
    onBlur: release,
    onKeyDown: (event: KeyboardEvent) => {
      if (!isPress(event)) return
      event.preventDefault()
      if (!event.repeat) onHold(true)
    },
    onKeyUp: (event: KeyboardEvent) => {
      if (!isPress(event)) return
      event.preventDefault()
      release()
    },
    // A screen reader only clicks, without a press before it: it switches.
    onClick: (event: MouseEvent) => {
      if (event.detail === 0) onHold(!held)
    },
    // A long touch would open it over the picture.
    onContextMenu: (event: MouseEvent) => event.preventDefault(),
  }
}
