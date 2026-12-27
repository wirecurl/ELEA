import type { QueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { closeHidden, HIDDEN_KEY } from '@/lib/api/endpoints'

/** The one message of the area, which goes when it closes. */
export const HIDDEN_TOAST = 'hidden'

/** On which a tab tells the others that it has closed the area. */
const LOCKED_CHANNEL = 'hidden-locked'

/**
 * Drops what the browser holds of the area, in every tab, then has the server close it, which does so by itself out of
 * reach.
 */
export function lockHidden(queryClient: QueryClient) {
  forgetHidden(queryClient)
  const tabs = new BroadcastChannel(LOCKED_CHANNEL)
  tabs.postMessage(null)
  tabs.close()
  closeHidden().catch(() => undefined)
}

/** Calls `onLocked` when another tab closes the area, until the returned function is called. */
export function watchOtherTabs(onLocked: () => void) {
  const tabs = new BroadcastChannel(LOCKED_CHANNEL)
  tabs.addEventListener('message', onLocked)
  return () => tabs.close()
}

/** Drops what the browser holds of an area that is closed. */
export function forgetHidden(queryClient: QueryClient) {
  void queryClient.cancelQueries({ queryKey: HIDDEN_KEY })
  queryClient.removeQueries({ queryKey: HIDDEN_KEY })
  toast.dismiss(HIDDEN_TOAST)
}
