import { useMutation, useQueryClient } from '@tanstack/react-query'

import type { Command } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'

import { applyOptimistic, invalidateAfter } from './cache'
import { sendCommand } from './send'

/**
 * Sends commands: favourites and archive show at once and return when the server refuses them, then everything the
 * command touched is fetched again. A refusal shows as a toast.
 */
export function useCommand() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: sendCommand,
    onMutate: (command: Command) => applyOptimistic(queryClient, command),
    onError: (error, _command, rollback) => {
      rollback?.()
      toastError(error)
    },
    onSettled: (_result, _error, command) => invalidateAfter(queryClient, command),
  })
}
