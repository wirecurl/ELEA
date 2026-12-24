import { describe, expect, it, vi } from 'vitest'

import { ApiError, NETWORK_ERROR } from '@/lib/api/client'

import { sendInBatches } from './batches'
import { MAX_COMMAND_ASSETS } from './send'

const ids = (count: number) => Array.from({ length: count }, (_, index) => `id-${index}`)

describe('sendInBatches', () => {
  it('sends batches the server takes, one after another, in order', async () => {
    const all = ids(MAX_COMMAND_ASSETS * 2 + 1)
    const send = vi.fn(async (batch: string[]) => batch[0])

    expect(await sendInBatches(all, send)).toEqual({
      done: all,
      answers: ['id-0', `id-${MAX_COMMAND_ASSETS}`, `id-${MAX_COMMAND_ASSETS * 2}`],
      failed: [],
      leftOut: [],
    })
    expect(send.mock.calls.map(([batch]) => batch.length)).toEqual([MAX_COMMAND_ASSETS, MAX_COMMAND_ASSETS, 1])
  })

  it('goes on after a failed batch and says which ids it held', async () => {
    const all = ids(MAX_COMMAND_ASSETS * 2 + 500)
    const send = vi.fn(async (batch: string[]) => {
      if (batch[0] === all[MAX_COMMAND_ASSETS]) throw new Error('refused')
    })

    const result = await sendInBatches(all, send)

    expect(send).toHaveBeenCalledTimes(3)
    expect(result.failed).toEqual(all.slice(MAX_COMMAND_ASSETS, MAX_COMMAND_ASSETS * 2))
    expect(result.done).toEqual([...all.slice(0, MAX_COMMAND_ASSETS), ...all.slice(MAX_COMMAND_ASSETS * 2)])
  })

  it('stops when the server is gone, and counts the rest as failed', async () => {
    const all = ids(5)
    const send = vi.fn(async (batch: string[]) => {
      if (batch.includes('id-2')) throw new ApiError(0, NETWORK_ERROR, 'no answer')
    })

    expect(await sendInBatches(all, send, { size: 2 })).toMatchObject({ done: ['id-0', 'id-1'], failed: all.slice(2) })
    expect(send).toHaveBeenCalledTimes(2)
  })

  it('leaves assets in the trash out when asked, and sends the rest again', async () => {
    const send = vi.fn(async (batch: string[]) => {
      const trashed = batch.filter((id) => id.startsWith('trashed'))
      if (trashed.length > 0) throw new ApiError(409, 'asset_trashed', 'in the trash', trashed)
    })

    expect(await sendInBatches(['a', 'trashed-1', 'b', 'trashed-2'], send, { leaveOut: 'asset_trashed' })).toEqual({
      done: ['a', 'b'],
      answers: [undefined],
      failed: [],
      leftOut: ['trashed-1', 'trashed-2'],
    })
    expect(send.mock.calls).toEqual([[['a', 'trashed-1', 'b', 'trashed-2']], [['a', 'b']]])
  })

  it('fails a batch of assets that are all in the trash or refused for another reason', async () => {
    const refusal = new ApiError(409, 'asset_trashed', 'in the trash', ['a'])
    expect(await sendInBatches(['a'], async () => Promise.reject(refusal), { leaveOut: 'asset_trashed' })).toEqual({
      done: [],
      answers: [],
      failed: [],
      leftOut: ['a'],
    })
    expect(await sendInBatches(['a', 'b'], async () => Promise.reject(refusal))).toEqual({
      done: [],
      answers: [],
      failed: ['a', 'b'],
      leftOut: [],
    })
  })

  it('says after each batch, however it went, of how many ids there is an answer', async () => {
    const send = async (batch: string[]) => {
      if (batch.includes('id-3')) throw new Error('refused')
      const late = batch.filter((id) => id === 'id-0')
      if (late.length > 0) throw new ApiError(409, 'photos_not_ready', 'no thumbnail', late)
    }
    const onProgress = vi.fn()

    const result = await sendInBatches(ids(5), send, { size: 2, leaveOut: 'photos_not_ready', onProgress })

    expect(result).toMatchObject({ done: ['id-1', 'id-4'], failed: ['id-2', 'id-3'], leftOut: ['id-0'] })
    expect(onProgress.mock.calls).toEqual([[2], [4], [5]])
  })

  it('sends nothing for no ids', async () => {
    const send = vi.fn(async () => undefined)

    expect(await sendInBatches([], send)).toEqual({ done: [], answers: [], failed: [], leftOut: [] })
    expect(send).not.toHaveBeenCalled()
  })
})
