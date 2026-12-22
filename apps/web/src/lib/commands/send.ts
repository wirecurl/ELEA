import { isTransient, request } from '@/lib/api/client'
import type { Command, CommandResult } from '@/lib/api/schema.gen'
import { uuidv7 } from '@/lib/uuid'

/** The most assets one command names, as the server takes them. */
export const MAX_COMMAND_ASSETS = 1000

/** Splits ids into runs that one command each can take. */
export function inBatches(ids: readonly string[]): string[][] {
  const batches: string[][] = []
  for (let start = 0; start < ids.length; start += MAX_COMMAND_ASSETS) {
    batches.push(ids.slice(start, start + MAX_COMMAND_ASSETS))
  }
  return batches
}

/** A command that got no answer is sent again after these delays. */
const RETRY_DELAYS_MS = [1_000, 3_000, 9_000]

const sleep = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds))

/**
 * Sends a command under a new id. Without an answer, or with a server error, it is sent again under the same id: the
 * server applies a command once however often it arrives, so a retry never doubles a change.
 */
export async function sendCommand(command: Command): Promise<CommandResult> {
  const id = uuidv7()
  for (let attempt = 0; ; attempt++) {
    try {
      return await request('post', '/api/commands', { body: { id, command } })
    } catch (error) {
      const delay = RETRY_DELAYS_MS[attempt]
      if (delay === undefined || !isTransient(error)) throw error
      await sleep(delay)
    }
  }
}
