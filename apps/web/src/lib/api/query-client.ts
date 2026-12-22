import { MutationCache, QueryCache, QueryClient } from '@tanstack/react-query'

import { isApiError, isTransient } from './client'
import { meQuery } from './endpoints'

const MAX_RETRIES = 2

/** Only failures that may pass are retried. */
const shouldRetry = (failureCount: number, error: unknown) => isTransient(error) && failureCount < MAX_RETRIES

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
