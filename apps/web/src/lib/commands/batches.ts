import { type ApiError, isApiError, isTransient } from '@/lib/api/client'

import { inBatches, MAX_COMMAND_ASSETS } from './send'

/** How a change sent in batches went. */
export interface BatchResult<Answer = unknown> {
  /** The ids of the batches the server applied. */
  done: string[]
  /** What the server answered to each of these batches. */
  answers: Answer[]
  /** The ids of the batches it refused, never answered or was not asked for any more. */
  failed: string[]
  /** The assets left out because of a refusal the caller asked to hear of, see {@link BatchOptions}. */
  leftOut: string[]
  /** The assets left out because they no longer exist, the user no longer sees them or they are in the trash. */
  gone: string[]
}

export interface BatchOptions {
  /** The code of another refusal for some of the assets, which are then left out as those that are gone are. */
  leaveOut?: string
  /** The most assets of a batch. */
  size?: number
  /** Hears of how many ids there is an answer after each batch. */
  onProgress?: (answered: number) => void
}

/** Whether the server refused a change only for assets that no longer exist, the user no longer sees or are in the trash. */
export const isGone = (error: unknown): error is ApiError =>
  isApiError(error, 'assets_not_found') || isApiError(error, 'asset_trashed')

/**
 * Sends `send` for the ids in batches the server takes, one after another. The batches stand alone, so one that fails
 * does not keep the later ones back, unless the server is away: each of them would wait in vain as long as the first.
 * What is gone does not keep the others of its batch back either.
 */
export async function sendInBatches<Answer>(
  ids: readonly string[],
  send: (batch: string[]) => Promise<Answer>,
  { leaveOut, size = MAX_COMMAND_ASSETS, onProgress }: BatchOptions = {},
): Promise<BatchResult<Answer>> {
  const result: BatchResult<Answer> = { done: [], answers: [], failed: [], leftOut: [], gone: [] }
  let away = false
  for (let batch of inBatches(ids, size)) {
    if (away) {
      result.failed.push(...batch)
      continue
    }
    while (batch.length > 0) {
      try {
        result.answers.push(await send(batch))
        result.done.push(...batch)
        break
      } catch (error) {
        const asked = leaveOut !== undefined && isApiError(error, leaveOut)
        const refused = new Set(asked || isGone(error) ? error.assetIds : [])
        const left = batch.filter((id) => !refused.has(id))
        if (left.length === batch.length) {
          result.failed.push(...batch)
          away = isTransient(error)
          break
        }
        result[asked ? 'leftOut' : 'gone'].push(...batch.filter((id) => refused.has(id)))
        batch = left
      }
    }
    onProgress?.(result.done.length + result.failed.length + result.leftOut.length + result.gone.length)
  }
  return result
}
