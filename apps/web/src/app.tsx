import { QueryClientProvider } from '@tanstack/react-query'
import { RouterProvider } from '@tanstack/react-router'

import { ThemeProvider } from '@/components/theme-provider'
import type { AppRouter } from '@/router'

export function App({ router }: { router: AppRouter }) {
  return (
    <ThemeProvider>
      <QueryClientProvider client={router.options.context.queryClient}>
        <RouterProvider router={router} />
      </QueryClientProvider>
    </ThemeProvider>
  )
}
