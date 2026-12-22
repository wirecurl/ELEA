import { inBatches } from './send'

/** How a change sent in batches went. */
export interface BatchResult {
  /** The ids of the batches the server applied. */
  done: string[]
  /** The ids of the batches it refused or never answered. */
  failed: string[]
}

/**
 * Sends `send` for the ids in batches the server takes, one after another. The batches stand alone, so one that fails
 * does not keep the later ones back.
 */
export async function sendInBatches(
  ids: readonly string[],
  send: (batch: string[]) => Promise<unknown>,
): Promise<BatchResult> {
  const result: BatchResult = { done: [], failed: [] }
  for (const batch of inBatches(ids)) {
    try {
      await send(batch)
      result.done.push(...batch)
    } catch {
      result.failed.push(...batch)
    }
  }
  return result
}
