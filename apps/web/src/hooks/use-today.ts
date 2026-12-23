import { useSyncExternalStore } from 'react'

import { localDay } from '@/lib/album-links'

/** The clock is read at least this often: a timer alone runs late once the computer has slept. */
const CHECK_MS = 60_000

function subscribe(onChange: () => void) {
  let timer: ReturnType<typeof setTimeout>
  const wait = () => {
    const now = new Date()
    const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1)
    timer = setTimeout(
      () => {
        onChange()
        wait()
      },
      Math.min(midnight.getTime() - now.getTime(), CHECK_MS),
    )
  }
  wait()
  return () => clearTimeout(timer)
}

/** Today where the browser is, as `YYYY-MM-DD`; it changes at midnight. */
export const useToday = () => useSyncExternalStore(subscribe, () => localDay(new Date()))
