import type { QueryClient } from '@tanstack/react-query'
import { createRootRouteWithContext, Link, Outlet, useRouter } from '@tanstack/react-router'

import { Button, buttonVariants } from '@/components/ui/button'
import { errorMessage } from '@/lib/api/errors'
import { m } from '@/paraglide/messages'

export const Route = createRootRouteWithContext<{ queryClient: QueryClient }>()({
  component: Outlet,
  errorComponent: RootError,
  notFoundComponent: NotFound,
})

function RootError({ error, reset }: { error: unknown; reset: () => void }) {
  const router = useRouter()
  return (
    <main className="flex min-h-svh flex-col items-center justify-center gap-4 px-4 text-center">
      <h1 className="text-headline">{m.error_title()}</h1>
      <p className="max-w-md text-balance text-muted-foreground">{errorMessage(error)}</p>
      <Button
        onClick={() => {
          reset()
          void router.invalidate()
        }}
      >
        {m.error_retry()}
      </Button>
    </main>
  )
}

function NotFound() {
  return (
    <main className="flex min-h-svh flex-col items-center justify-center gap-4 px-4 text-center">
      <h1 className="text-headline">{m.not_found_title()}</h1>
      <Link to="/" className={buttonVariants({ variant: 'outline' })}>
        {m.not_found_home()}
      </Link>
    </main>
  )
}
