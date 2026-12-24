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
      gone: [],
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

  it('leaves out what is gone or in the trash and sends the rest again', async () => {
    const send = vi.fn(async (batch: string[]) => {
      const deleted = batch.filter((id) => id.startsWith('deleted'))
      if (deleted.length > 0) throw new ApiError(404, 'assets_not_found', 'not there', deleted)
      const trashed = batch.filter((id) => id.startsWith('trashed'))
      if (trashed.length > 0) throw new ApiError(409, 'asset_trashed', 'in the trash', trashed)
    })
    const all = ['a', 'trashed-1', 'b', 'deleted', 'trashed-2']

    expect(await sendInBatches(all, send)).toEqual({
      done: ['a', 'b'],
      answers: [undefined],
      failed: [],
      leftOut: [],
      gone: ['deleted', 'trashed-1', 'trashed-2'],
    })
    expect(send.mock.calls).toEqual([[all], [['a', 'trashed-1', 'b', 'trashed-2']], [['a', 'b']]])
    expect(await sendInBatches(all, send, { leaveOut: 'asset_trashed' })).toMatchObject({
      done: ['a', 'b'],
      leftOut: ['trashed-1', 'trashed-2'],
      gone: ['deleted'],
    })
  })

  it('goes on to the next batch when all of one is gone', async () => {
    const send = async (batch: string[]) => {
      if (batch.includes('id-0')) throw new ApiError(404, 'assets_not_found', 'not there', batch)
    }

    expect(await sendInBatches(ids(3), send, { size: 2 })).toMatchObject({ done: ['id-2'], gone: ['id-0', 'id-1'] })
  })

  it('fails a batch that is refused for another reason, or for assets it does not hold', async () => {
    for (const error of [
      new ApiError(403, 'move_forbidden', 'not yours', ['a']),
      new ApiError(409, 'asset_trashed', 'in the trash'),
      new ApiError(404, 'assets_not_found', 'not there', ['c']),
    ]) {
      const send = vi.fn(async () => Promise.reject(error))
      expect(await sendInBatches(['a', 'b'], send)).toMatchObject({ done: [], failed: ['a', 'b'], gone: [] })
      expect(send).toHaveBeenCalledOnce()
    }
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

    expect(await sendInBatches([], send)).toEqual({ done: [], answers: [], failed: [], leftOut: [], gone: [] })
    expect(send).not.toHaveBeenCalled()
  })
})
