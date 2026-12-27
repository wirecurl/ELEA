import { useEffect, useEffectEvent } from 'react'
import { flushSync } from 'react-dom'

import { isApiError } from '@/lib/api/client'
import { keepHiddenOpen } from '@/lib/api/endpoints'
import { watchOtherTabs } from '@/lib/hidden-area'

/** How long the server keeps the area open without a request. */
export const IDLE_LOCK_MS = 5 * 60_000
/** While somebody is there, the server hears of it this often at most. */
export const KEEP_OPEN_MS = 30_000
const CHECK_MS = 5_000

const ACTIVITY = ['pointerdown', 'pointermove', 'keydown', 'wheel', 'touchmove'] as const

const isPlaying = () => [...document.querySelectorAll('video')].some((video) => !video.paused && !video.ended)

/**
 * Locks the hidden area once nobody has touched the page for a while and no video plays, and when the page goes away;
 * until then the server keeps it open, also while nothing is loaded. Another tab that locks it does so for the whole
 * browser, and `onLockedElsewhere` follows here.
 */
export function useIdleLock(active: boolean, lock: () => void, onLockedElsewhere: () => void) {
  const onLock = useEffectEvent(lock)
  const onLockElsewhere = useEffectEvent(onLockedElsewhere)
  useEffect(() => {
    if (!active) return
    let last = Date.now()
    let told = last
    const isOver = () => Date.now() - last >= IDLE_LOCK_MS
    const onActivity = () => {
      // The first touch after the device has slept comes before the timers.
      if (isOver()) return onLock()
      last = Date.now()
      if (last - told < KEEP_OPEN_MS) return
      told = last
      keepHiddenOpen().catch((error: unknown) => isApiError(error, 'confirmation_required') && onLock())
    }
    const check = () => {
      if (isOver()) onLock()
      else if (isPlaying()) onActivity()
    }
    // The browser may keep the page as it is and show it again on the way back.
    const onLeave = () => flushSync(onLock)

    const timer = setInterval(check, CHECK_MS)
    for (const type of ACTIVITY) window.addEventListener(type, onActivity, { passive: true, capture: true })
    document.addEventListener('visibilitychange', check)
    window.addEventListener('pagehide', onLeave)
    const stopWatching = watchOtherTabs(() => onLockElsewhere())
    return () => {
      stopWatching()
      clearInterval(timer)
      for (const type of ACTIVITY) window.removeEventListener(type, onActivity, { capture: true })
      document.removeEventListener('visibilitychange', check)
      window.removeEventListener('pagehide', onLeave)
    }
  }, [active])
}
