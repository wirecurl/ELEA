import { useEffect } from 'react'

/** Keeps the screen on while `active`, where the browser can. It lets go of the lock whenever the page is hidden. */
export function useWakeLock(active: boolean) {
  useEffect(() => {
    // Missing in older browsers and wherever the page is not served over HTTPS.
    if (!active || !('wakeLock' in navigator)) return
    let lock: WakeLockSentinel | undefined
    let ended = false
    const ask = () => {
      if (document.visibilityState !== 'visible') return
      navigator.wakeLock.request('screen').then(
        (granted) => {
          if (ended) void granted.release()
          else lock = granted
        },
        // Refused, as with a low battery: the slideshow goes on all the same.
        () => undefined,
      )
    }
    ask()
    document.addEventListener('visibilitychange', ask)
    return () => {
      ended = true
      document.removeEventListener('visibilitychange', ask)
      void lock?.release()
    }
  }, [active])
}
