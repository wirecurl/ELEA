import { QueryClientProvider } from '@tanstack/react-query'
import { createRouter, RouterProvider } from '@tanstack/react-router'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'

import { ThemeProvider } from './components/theme-provider'
import './index.css'
import { createQueryClient } from './lib/api/query-client'
import { PRODUCT_NAME } from './lib/product'
import { getLocale } from './paraglide/runtime'
import { routeTree } from './routeTree.gen'

document.documentElement.lang = getLocale()
document.title = PRODUCT_NAME

// Rerunning the route guards sends the user to sign-in.
const queryClient = createQueryClient({ onSessionEnded: () => void router.invalidate() })
const router = createRouter({ routeTree, context: { queryClient }, defaultPreload: 'intent' })

declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router
  }
}

const root = document.getElementById('root')
if (!root) throw new Error('index.html has no #root element')

createRoot(root).render(
  <StrictMode>
    <ThemeProvider>
      <QueryClientProvider client={queryClient}>
        <RouterProvider router={router} />
      </QueryClientProvider>
    </ThemeProvider>
  </StrictMode>,
)
