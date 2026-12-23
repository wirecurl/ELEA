import { useEffect } from 'react'

/** Keeps the screen on while `active`, since a phone that locks itself stops what the page is doing. */
export function useWakeLock(active: boolean) {
  useEffect(() => {
    // Old browsers and insecure addresses do not have it.
    if (!active || !('wakeLock' in navigator)) return
    let lock: WakeLockSentinel | undefined
    let over = false
    const release = () => void lock?.release().catch(() => undefined)
    const ask = () => {
      if (document.visibilityState !== 'visible') return
      // Refused when the battery is low.
      navigator.wakeLock.request('screen').then(
        (granted) => {
          lock = granted
          if (over) release()
        },
        () => undefined,
      )
    }
    ask()
    // The browser takes it back whenever the page is out of sight.
    document.addEventListener('visibilitychange', ask)
    return () => {
      over = true
      document.removeEventListener('visibilitychange', ask)
      release()
    }
  }, [active])
}
