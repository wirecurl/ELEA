import { useSyncExternalStore } from 'react'

const DENSE_QUERY = '(min-resolution: 1.01dppx)'

function subscribe(onChange: () => void) {
  const query = window.matchMedia(DENSE_QUERY)
  query.addEventListener('change', onChange)
  return () => query.removeEventListener('change', onChange)
}

/** Whether the screen has more pixels than CSS counts, which changes with the zoom of the browser and the screen. */
export function useDenseScreen(): boolean {
  return useSyncExternalStore(subscribe, () => window.matchMedia(DENSE_QUERY).matches)
}
