import { MutationCache, QueryCache, QueryClient } from '@tanstack/react-query'

import { ApiError, isApiError, NETWORK_ERROR } from './client'
import { meQuery } from './endpoints'

const MAX_RETRIES = 2

/** Only failures that may pass are retried: no answer, or a server error. */
function shouldRetry(failureCount: number, error: unknown): boolean {
  const transient = error instanceof ApiError && (error.code === NETWORK_ERROR || error.status >= 500)
  return transient && failureCount < MAX_RETRIES
}

/**
 * The app's query client. When a request finds the session gone while a user is signed in, it drops
 * everything cached for that user and calls `onSessionEnded`, which sends the app back to sign-in.
 */
export function createQueryClient({ onSessionEnded }: { onSessionEnded: () => void }): QueryClient {
  const onError = (error: unknown) => {
    if (!isApiError(error, 'unauthenticated') || queryClient.getQueryData(meQuery.queryKey) === undefined) return
    queryClient.clear()
    onSessionEnded()
  }
  const queryClient = new QueryClient({
    queryCache: new QueryCache({ onError }),
    mutationCache: new MutationCache({ onError }),
    defaultOptions: { queries: { retry: shouldRetry } },
  })
  return queryClient
}
