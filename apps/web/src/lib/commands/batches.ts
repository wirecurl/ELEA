import { isApiError } from '@/lib/api/client'

import { inBatches } from './send'

/** How a change sent in batches went. */
export interface BatchResult<Answer = unknown> {
  /** The ids of the batches the server applied. */
  done: string[]
  /** What the server answered to each of these batches. */
  answers: Answer[]
  /** The ids of the batches it refused or never answered. */
  failed: string[]
  /** Assets in the trash that `skipTrashed` left out. */
  trashed: string[]
}

/** Whether the server refused a request for naming assets in the trash. */
export const isTrashedRefusal = (error: unknown) => isApiError(error, 'asset_trashed')

/**
 * Sends `send` for the ids in batches the server takes, one after another. The batches stand alone, so one that fails
 * does not keep the later ones back. With `skipTrashed`, a batch refused for assets in the trash goes again without
 * them, so the others still get the change.
 */
export async function sendInBatches<Answer>(
  ids: readonly string[],
  send: (batch: string[]) => Promise<Answer>,
  { skipTrashed = false }: { skipTrashed?: boolean } = {},
): Promise<BatchResult<Answer>> {
  const result: BatchResult<Answer> = { done: [], answers: [], failed: [], trashed: [] }
  for (let batch of inBatches(ids)) {
    while (batch.length > 0) {
      try {
        result.answers.push(await send(batch))
        result.done.push(...batch)
        break
      } catch (error) {
        const trashed = new Set(skipTrashed && isTrashedRefusal(error) ? error.assetIds : [])
        const left = batch.filter((id) => !trashed.has(id))
        if (left.length === batch.length) {
          result.failed.push(...batch)
          break
        }
        result.trashed.push(...batch.filter((id) => trashed.has(id)))
        batch = left
      }
    }
  }
  return result
}
