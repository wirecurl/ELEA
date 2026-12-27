import { createRouter, type RouterHistory } from '@tanstack/react-router'

import { createQueryClient } from '@/lib/api/query-client'
import { followScope } from '@/lib/library-scope'
import { routeTree } from '@/routeTree.gen'

/** The app's router with its own query client; tests pass a memory history. */
export function createAppRouter(history?: RouterHistory) {
  // Rerunning the route guards sends the user to sign-in.
  const queryClient = createQueryClient({ onSessionEnded: () => void router.invalidate() })
  const router = createRouter({ routeTree, history, context: { queryClient }, defaultPreload: 'intent' })
  followScope(router)
  return router
}

export type AppRouter = ReturnType<typeof createAppRouter>

declare module '@tanstack/react-router' {
  interface Register {
    router: AppRouter
  }

  interface HistoryState {
    /** The viewer was opened from the grid under it, such as the timeline, so closing it goes back there. */
    fromTimeline?: boolean
    /** The hidden photo or video in the viewer. Its address does not name it, as the history of the browser would. */
    hiddenAsset?: string
  }

  interface StaticDataRouteOption {
    /** The page title in the header and the browser tab. */
    title?: () => string
    /** The page takes uploads: the header shows the upload button. */
    uploads?: boolean
    /** The header shows the title to screen readers only. */
    titleHidden?: boolean
  }
}
