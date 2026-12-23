import { type KeyboardEvent, type MouseEvent, type PointerEvent, useEffect, useRef } from 'react'

import { isPlainKey } from '@/lib/shortcuts'

/** How long a press lasts to count as holding rather than as a tap. */
export const HOLD_MS = 350

export const PEEK_KEY = 'O'

const isPress = (event: KeyboardEvent) => event.key === ' ' || event.key === 'Enter'

/**
 * Another look at a photo, such as its original: a tap switches to it and the next one back, holding shows it for as
 * long as it is held. `button` are the props of a button that does it, `onKey` does it with the key O and says
 * whether it took the event.
 */
export function usePeek(on: boolean, setOn: (on: boolean) => void) {
  const since = useRef<number>(undefined)
  const listening = useRef<AbortController>(undefined)
  useEffect(() => () => listening.current?.abort(), [])

  const press = () => {
    since.current = on ? undefined : performance.now()
    setOn(!on)
  }
  const release = () => {
    if (since.current === undefined) return
    if (performance.now() - since.current >= HOLD_MS) setOn(false)
    since.current = undefined
  }
  const latest = useRef(release)
  useEffect(() => {
    latest.current = release
  })

  return {
    onKey: (event: KeyboardEvent) => {
      if (!isPlainKey(event, PEEK_KEY)) return false
      if (event.repeat) return true
      press()
      // The key may come up over something else, or never when the window loses it.
      listening.current?.abort()
      const listener = new AbortController()
      listening.current = listener
      const end = () => {
        listener.abort()
        latest.current()
      }
      window.addEventListener('keyup', (up) => up.key.toUpperCase() === PEEK_KEY && end(), listener)
      window.addEventListener('blur', end, listener)
      return true
    },
    button: {
      'aria-pressed': on,
      'aria-keyshortcuts': PEEK_KEY,
      onPointerDown: (event: PointerEvent) => {
        if (event.button === 0) press()
      },
      onPointerUp: release,
      onPointerLeave: release,
      onPointerCancel: release,
      onBlur: release,
      onKeyDown: (event: KeyboardEvent) => {
        if (!isPress(event)) return
        event.preventDefault()
        if (!event.repeat) press()
      },
      onKeyUp: (event: KeyboardEvent) => {
        if (!isPress(event)) return
        event.preventDefault()
        release()
      },
      // A screen reader only clicks, without a press before it.
      onClick: (event: MouseEvent) => {
        if (event.detail === 0) setOn(!on)
      },
      // A long touch would open it over the picture.
      onContextMenu: (event: MouseEvent) => event.preventDefault(),
    },
  }
}
