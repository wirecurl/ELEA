import type { useRouter } from '@tanstack/react-router'

/**
 * Goes back to the grid the viewer was opened from, which stays where the viewer brought its last asset into view.
 * There, the router puts the page at its top once it has rendered, and the browser a moment later where it was when
 * the viewer opened; the page is taken back each time as it scrolls, which comes before it is painted.
 */
export function backToGrid(router: ReturnType<typeof useRouter>) {
  const kept = window.scrollY
  const hold = () => {
    if (Math.abs(window.scrollY - kept) >= 1) window.scrollTo({ top: kept })
  }
  window.addEventListener('scroll', hold)
  const unsubscribe = router.subscribe('onRendered', () => {
    unsubscribe()
    hold()
    requestAnimationFrame(() => requestAnimationFrame(() => window.removeEventListener('scroll', hold)))
  })
  router.history.back()
}
