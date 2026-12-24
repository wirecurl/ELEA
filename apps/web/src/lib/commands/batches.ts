import { isApiError, isTransient } from '@/lib/api/client'

import { inBatches, MAX_COMMAND_ASSETS } from './send'

/** How a change sent in batches went. */
export interface BatchResult<Answer = unknown> {
  /** The ids of the batches the server applied. */
  done: string[]
  /** What the server answered to each of these batches. */
  answers: Answer[]
  /** The ids of the batches it refused, never answered or was not asked for any more. */
  failed: string[]
  /** The assets that were left out, see {@link BatchOptions}. */
  leftOut: string[]
}

export interface BatchOptions {
  /** The code of a refusal for some of the assets, which are then left out so that the others still get the change. */
  leaveOut?: string
  /** The most assets of a batch. */
  size?: number
  /** Hears of how many ids there is an answer after each batch. */
  onProgress?: (answered: number) => void
}

/**
 * Sends `send` for the ids in batches the server takes, one after another. The batches stand alone, so one that fails
 * does not keep the later ones back, unless the server is gone: each of them would wait in vain as long as the first.
 */
export async function sendInBatches<Answer>(
  ids: readonly string[],
  send: (batch: string[]) => Promise<Answer>,
  { leaveOut, size = MAX_COMMAND_ASSETS, onProgress }: BatchOptions = {},
): Promise<BatchResult<Answer>> {
  const result: BatchResult<Answer> = { done: [], answers: [], failed: [], leftOut: [] }
  let gone = false
  for (let batch of inBatches(ids, size)) {
    if (gone) {
      result.failed.push(...batch)
      continue
    }
    while (batch.length > 0) {
      try {
        result.answers.push(await send(batch))
        result.done.push(...batch)
        break
      } catch (error) {
        const refused = new Set(leaveOut !== undefined && isApiError(error, leaveOut) ? error.assetIds : [])
        const left = batch.filter((id) => !refused.has(id))
        if (left.length === batch.length) {
          result.failed.push(...batch)
          gone = isTransient(error)
          break
        }
        result.leftOut.push(...batch.filter((id) => refused.has(id)))
        batch = left
      }
    }
    onProgress?.(result.done.length + result.failed.length + result.leftOut.length)
  }
  return result
}
