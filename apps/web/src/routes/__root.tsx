import type { QueryClient } from '@tanstack/react-query'
import { createRootRouteWithContext, Outlet } from '@tanstack/react-router'

import { m } from '@/paraglide/messages'

export const Route = createRootRouteWithContext<{ queryClient: QueryClient }>()({
  component: Outlet,
  errorComponent: ({ reset }) => (
    <main className="grid min-h-svh place-content-center gap-3 text-center">
      <p>{m.error_title()}</p>
      <button type="button" className="underline" onClick={reset}>
        {m.error_retry()}
      </button>
    </main>
  ),
})
