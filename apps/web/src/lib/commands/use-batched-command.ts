import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'

import { isApiError } from '@/lib/api/client'
import type { Command, CommandResult } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { type BatchOptions, type BatchResult, sendInBatches } from './batches'
import { applyOptimistic, invalidateAfter } from './cache'
import { sendCommand } from './send'

/** Of the mutations that send a batch. While one runs, the rest of the change is still to come. */
export const BATCH_KEY = ['batch']

/** Says how many assets a change left alone when only some of its batches went through. */
export function reportPartial({ done, failed }: Pick<BatchResult, 'done' | 'failed'>) {
  if (failed.length === 0 || done.length === 0) return
  toast.error(
    m.batch_failed({
      count: failed.length,
      failed: formatCount(failed.length),
      total: formatCount(done.length + failed.length),
      done: formatCount(done.length),
    }),
  )
}

/**
 * Sends a command for any number of assets, in batches the server takes. A refused batch shows as a toast, as with
 * `useCommand`, and the later ones still go; when only some went through, another toast says how many did not. Of assets
 * that `leaveOut` leaves out there is no toast; the caller says what became of them. What can show at once does so for
 * all assets together, and what the batches changed is fetched again after the last one.
 */
export function useBatchedCommand() {
  const queryClient = useQueryClient()
  const { mutateAsync } = useMutation({ mutationKey: BATCH_KEY, mutationFn: sendCommand })
  const [running, setRunning] = useState(0)

  const send = async (
    ids: readonly string[],
    make: (assetIds: string[]) => Command,
    options: BatchOptions = {},
  ): Promise<BatchResult<CommandResult>> => {
    const { leaveOut } = options
    const sent: Command[] = []
    const sendBatch = (batch: string[]) => {
      const command = make(batch)
      sent.push(command)
      return mutateAsync(command).catch((error: unknown) => {
        if (leaveOut === undefined || !isApiError(error, leaveOut)) toastError(error)
        throw error
      })
    }
    setRunning((count) => count + 1)
    try {
      const rollback = await applyOptimistic(queryClient, make([...ids]))
      const result = await sendInBatches(ids, sendBatch, options)
      if (result.done.length === 0) rollback()
      await invalidateAfter(queryClient, ...sent)
      reportPartial(result)
      return result
    } finally {
      setRunning((count) => count - 1)
    }
  }

  return { pending: running > 0, send }
}
