import { useEffect, useRef } from 'react'

/**
 * Takes the whole screen while the slideshow is open, where the browser can; iPhones cannot. `enter` belongs into the
 * click or key press that starts it. Leaving it, as Escape does, is `onLeave`.
 */
export function useFullScreen(open: boolean, onLeave: () => void) {
  // Asked of the page, not of the slideshow, or its menus and tooltips would be behind it.
  const entered = useRef(false)
  const latestLeave = useRef(onLeave)
  useEffect(() => {
    latestLeave.current = onLeave
  })
  useEffect(() => {
    if (!open) return
    const onChange = () => {
      if (document.fullscreenElement) {
        entered.current = true
      } else if (entered.current) {
        entered.current = false
        latestLeave.current()
      }
    }
    document.addEventListener('fullscreenchange', onChange)
    return () => {
      document.removeEventListener('fullscreenchange', onChange)
      entered.current = false
      if (document.fullscreenElement) void document.exitFullscreen().catch(() => undefined)
    }
  }, [open])
  return {
    enter: () => {
      if (document.fullscreenEnabled) document.documentElement.requestFullscreen().catch(() => undefined)
    },
  }
}
