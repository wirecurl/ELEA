import { describe, expect, it, vi } from 'vitest'

import { sendInBatches } from './batches'
import { MAX_COMMAND_ASSETS } from './send'

const ids = (count: number) => Array.from({ length: count }, (_, index) => `id-${index}`)

describe('sendInBatches', () => {
  it('sends batches the server takes, one after another, in order', async () => {
    const all = ids(MAX_COMMAND_ASSETS * 2 + 1)
    const send = vi.fn(async (_batch: string[]) => undefined)

    expect(await sendInBatches(all, send)).toEqual({ done: all, failed: [] })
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

  it('sends nothing for no ids', async () => {
    const send = vi.fn(async () => undefined)

    expect(await sendInBatches([], send)).toEqual({ done: [], failed: [] })
    expect(send).not.toHaveBeenCalled()
  })
})
