import type { QueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { closeHidden, exportsQuery, HIDDEN_KEY, isUnlocked } from '@/lib/api/endpoints'
import type { Export } from '@/lib/api/schema.gen'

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

/** Closes the area where it is open for an export. */
export function lockExports(queryClient: QueryClient) {
  if (forgetExports(queryClient)) lockHidden(queryClient)
}

/** Makes the browser tell as little of exports with hidden photos as the server does now. Says whether it told more. */
export function forgetExports(queryClient: QueryClient): boolean {
  const { queryKey } = exportsQuery
  const exports = queryClient.getQueryData(queryKey)
  if (!exports?.some(isUnlocked)) return false
  void queryClient.cancelQueries({ queryKey })
  const locked = ({ id, libraryId, createdAt, includesHidden }: Export): Export => ({
    id,
    libraryId,
    state: 'locked',
    createdAt,
    includesHidden,
    photos: 0,
    size: 0,
    missing: 0,
    parts: [],
  })
  queryClient.setQueryData(
    queryKey,
    exports.map((item) => (isUnlocked(item) ? locked(item) : item)),
  )
  return true
}

/** Drops what the browser holds of an area that is closed. */
export function forgetHidden(queryClient: QueryClient) {
  void queryClient.cancelQueries({ queryKey: HIDDEN_KEY })
  queryClient.removeQueries({ queryKey: HIDDEN_KEY })
  toast.dismiss(HIDDEN_TOAST)
}
