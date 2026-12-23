import { isApiError, isTransient, request } from '@/lib/api/client'
import type { Command, CommandResult } from '@/lib/api/schema.gen'
import { uuidv7 } from '@/lib/uuid'

/** The most assets one command names, as the server takes them. */
export const MAX_COMMAND_ASSETS = 1000

/** Splits ids into runs of `size`, by default as many as one command can take. */
export function inBatches(ids: readonly string[], size = MAX_COMMAND_ASSETS): string[][] {
  const batches: string[][] = []
  for (let start = 0; start < ids.length; start += size) {
    batches.push(ids.slice(start, start + size))
  }
  return batches
}

/** A command is sent again after these delays. */
const RETRY_DELAYS_MS = [1_000, 3_000, 9_000]

const sleep = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds))

/** What may pass when the same is sent again: no answer, a server error, or a photo that was edited just then. */
const mayPass = (error: unknown) => isTransient(error) || isApiError(error, 'photos_changed')

/**
 * Sends a command under a new id, and again under the same id after what may pass: the server applies a command once
 * however often it arrives, so a retry never doubles a change.
 */
export async function sendCommand(command: Command): Promise<CommandResult> {
  const id = uuidv7()
  for (let attempt = 0; ; attempt++) {
    try {
      return await request('post', '/api/commands', { body: { id, command } })
    } catch (error) {
      const delay = RETRY_DELAYS_MS[attempt]
      if (delay === undefined || !mayPass(error)) throw error
      await sleep(delay)
    }
  }
}
