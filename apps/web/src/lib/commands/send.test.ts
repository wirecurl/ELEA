import { afterEach, describe, expect, it, vi } from 'vitest'

import { ApiError, NETWORK_ERROR } from '@/lib/api/client'
import type { Command } from '@/lib/api/schema.gen'
import { apiError, applied, commandOf, mockApi } from '@/test/api'

import { inBatches, MAX_COMMAND_ASSETS, sendCommand } from './send'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

const command: Command = { type: 'setFavourite', assetIds: ['a'], favourite: true }

/** Runs `promise` while letting the retry delays pass. */
async function settle<T>(promise: Promise<T>): Promise<PromiseSettledResult<T>> {
  const settled = Promise.allSettled([promise])
  await vi.runAllTimersAsync()
  const [result] = await settled
  if (!result) throw new Error('no result')
  return result
}

describe('sendCommand', () => {
  it('sends the command under a new UUIDv7', async () => {
    const calls = mockApi({ 'POST /api/commands': applied })

    const result = await sendCommand(command)

    expect(calls).toHaveLength(1)
    const body = commandOf(calls[0])
    expect(body.command).toEqual(command)
    expect(body.id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7/)
    expect(result.id).toBe(body.id)
    expect((await sendCommand(command)).id).not.toBe(body.id)
  })

  it('sends it again under the same id when no answer came or the server failed', async () => {
    vi.useFakeTimers()
    const answers = [() => Promise.reject(new TypeError('Failed to fetch')), () => apiError(503, 'internal'), applied]
    const calls = mockApi({ 'POST /api/commands': (call) => (answers.shift() ?? applied)(call) })

    const result = await settle(sendCommand(command))

    expect(result.status).toBe('fulfilled')
    const ids = calls.map((call) => commandOf(call).id)
    expect(ids).toHaveLength(3)
    expect(new Set(ids).size).toBe(1)
  })

  it('sends it again when a photo was edited just then', async () => {
    vi.useFakeTimers()
    const answers = [() => apiError(409, 'photos_changed')]
    const calls = mockApi({ 'POST /api/commands': (call) => (answers.shift() ?? applied)(call) })

    expect((await settle(sendCommand(command))).status).toBe('fulfilled')
    expect(calls).toHaveLength(2)
  })

  it('gives up after its retries', async () => {
    vi.useFakeTimers()
    const calls = mockApi({ 'POST /api/commands': () => Promise.reject(new TypeError('Failed to fetch')) })

    const result = await settle(sendCommand(command))

    expect(calls).toHaveLength(4)
    expect(result).toMatchObject({ status: 'rejected', reason: { code: NETWORK_ERROR } })
  })

  it('does not repeat a command the server refused', async () => {
    const calls = mockApi({ 'POST /api/commands': () => apiError(409, 'command_conflict') })

    const error: unknown = await sendCommand(command).catch((caught: unknown) => caught)

    expect(error).toBeInstanceOf(ApiError)
    expect(error).toMatchObject({ status: 409, code: 'command_conflict' })
    expect(calls).toHaveLength(1)
  })
})

describe('inBatches', () => {
  it('splits ids into runs that one command each takes, in their order', () => {
    const ids = Array.from({ length: MAX_COMMAND_ASSETS * 2 + 1 }, (_, index) => `id-${index}`)

    const batches = inBatches(ids)

    expect(batches.map((batch) => batch.length)).toEqual([MAX_COMMAND_ASSETS, MAX_COMMAND_ASSETS, 1])
    expect(batches.flat()).toEqual(ids)
  })

  it('keeps a run that fits in one, and makes none of nothing', () => {
    expect(inBatches(['a', 'b'])).toEqual([['a', 'b']])
    expect(inBatches([])).toEqual([])
  })
})
