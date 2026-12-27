import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'

import { isApiError } from '@/lib/api/client'
import type { Command, CommandResult } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { type BatchOptions, type BatchResult, isGone, sendInBatches } from './batches'
import { applyOptimistic, invalidateAfter } from './cache'
import { sendCommand } from './send'

/** Of the mutations that send a batch. While one runs, the rest of the change is still to come. */
export const BATCH_KEY = ['batch']

interface ReportOptions extends BatchOptions {
  /** The refusals after which the change is as good as done for the assets they name, as it was to take those away. */
  goneIsDone?: readonly string[]
}

/**
 * Like {@link sendInBatches}, and says by toasts why a batch was refused, how many assets were left alone when only some
 * batches went through, and how many are gone. Only of what `leaveOut` leaves out there is no toast.
 */
export async function sendAndReport<Answer>(
  ids: readonly string[],
  send: (batch: string[]) => Promise<Answer>,
  { goneIsDone = [], ...options }: ReportOptions = {},
): Promise<BatchResult<Answer>> {
  let refusal: unknown
  const settled = new Set<string>()
  const result = await sendInBatches(
    ids,
    (batch) =>
      send(batch).catch((error: unknown) => {
        if (options.leaveOut !== undefined && isApiError(error, options.leaveOut)) throw error
        if (isGone(error) && batch.some((id) => error.assetIds.includes(id))) {
          if (goneIsDone.some((code) => isApiError(error, code))) error.assetIds.forEach((id) => settled.add(id))
          else refusal = error
        } else toastError(error)
        throw error
      }),
    options,
  )
  result.done.push(...result.gone.filter((id) => settled.has(id)))
  result.gone = result.gone.filter((id) => !settled.has(id))
  const { done, failed, gone } = result
  if (done.length === 0) {
    if (gone.length > 0) toastError(refusal)
    return result
  }
  if (failed.length > 0) {
    toast.error(
      m.batch_failed({
        count: failed.length,
        failed: formatCount(failed.length),
        total: formatCount(done.length + failed.length),
        done: formatCount(done.length),
      }),
    )
  }
  if (gone.length > 0) toast.warning(m.batch_gone({ count: gone.length, shown: formatCount(gone.length) }))
  return result
}

/** Removing is done for what is gone; what is in the trash is not hidden, though, and shows there. */
const GONE_IS_DONE: Partial<Record<Command['type'], readonly string[]>> = {
  trash: ['assets_not_found', 'asset_trashed'],
  deletePermanently: ['assets_not_found', 'asset_trashed'],
  hide: ['assets_not_found'],
}

export interface SendOptions extends BatchOptions {
  /** Hears how it went before what the batches changed is fetched again. */
  onApplied?: (result: BatchResult<CommandResult>) => void
}

/**
 * Sends a command for any number of assets, in batches the server takes. A refused batch shows as a toast, as with
 * `useCommand`, and the later ones still go, see {@link sendAndReport}. Of assets that `leaveOut` leaves out there is no
 * toast; the caller says what became of them. What can show at once does so for all assets together, and what the batches
 * changed is fetched again after the last one.
 */
export function useBatchedCommand() {
  const queryClient = useQueryClient()
  const { mutateAsync } = useMutation({ mutationKey: BATCH_KEY, mutationFn: sendCommand })
  const [running, setRunning] = useState(0)

  const send = async (
    ids: readonly string[],
    make: (assetIds: string[]) => Command,
    { onApplied, ...options }: SendOptions = {},
  ): Promise<BatchResult<CommandResult>> => {
    const sent: Command[] = []
    const sendBatch = (batch: string[]) => {
      const command = make(batch)
      sent.push(command)
      return mutateAsync(command)
    }
    setRunning((count) => count + 1)
    try {
      const whole = make([...ids])
      const rollback = await applyOptimistic(queryClient, whole)
      const result = await sendAndReport(ids, sendBatch, { ...options, goneIsDone: GONE_IS_DONE[whole.type] })
      if (result.done.length === 0) rollback()
      onApplied?.(result)
      await invalidateAfter(queryClient, ...sent)
      return result
    } finally {
      setRunning((count) => count - 1)
    }
  }

  return { pending: running > 0, send }
}
