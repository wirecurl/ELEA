import { useState } from 'react'
import { toast } from 'sonner'

import type { Command } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

import { type BatchResult, sendInBatches } from './batches'
import { useCommand } from './use-command'

/** Says how many assets a change left alone when only some of its batches went through. */
export function reportPartial({ done, failed }: BatchResult) {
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
 * `useCommand`, and the later ones still go; when only some went through, another toast says how many did not.
 */
export function useBatchedCommand() {
  const { mutateAsync } = useCommand()
  const [running, setRunning] = useState(0)

  const send = async (ids: readonly string[], make: (assetIds: string[]) => Command): Promise<BatchResult> => {
    setRunning((count) => count + 1)
    try {
      const result = await sendInBatches(ids, (batch) => mutateAsync(make(batch)))
      reportPartial(result)
      return result
    } finally {
      setRunning((count) => count - 1)
    }
  }

  return { pending: running > 0, send }
}
