import { useMutation, useQueryClient } from '@tanstack/react-query'

import type { Command } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'

import { applyOptimistic, invalidateAfter } from './cache'
import { sendCommand } from './send'

/**
 * Sends commands: favourites, the archive, stars and keywords show at once and return when the server refuses them, then
 * everything the command touched is fetched again. A refusal shows as a toast, unless `handled` says the caller deals
 * with it.
 */
export function useCommand({ handled }: { handled?: (error: unknown) => boolean } = {}) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: sendCommand,
    onMutate: (command: Command) => applyOptimistic(queryClient, command),
    onError: (error, _command, rollback) => {
      rollback?.()
      if (!handled?.(error)) toastError(error)
    },
    onSettled: (_result, _error, command) => invalidateAfter(queryClient, command),
  })
}
