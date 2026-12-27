import { beforeEach, expect, it, vi } from 'vitest'

import type { Rect } from '@/lib/photo-edit'

import type { Drawing, Part } from './module'
import type { RetouchAnswer, RetouchRequest } from './requests'

const drawing: Drawing = {
  spots: [{ radius: 0.01, pieces: [{ points: [[0.4, 0.3]], from: [0.1, 0] }] }],
  size: { width: 8, height: 4 },
  within: { left: 0, top: 0, width: 8, height: 4 },
}
const area: Rect = { left: 1, top: 2, width: 2, height: 1 }
const part = (value: number): Part => ({ area, data: new Uint8ClampedArray(8).fill(value) })

let started: FakeWorker[] = []
/** Answers when a test says so. */
class FakeWorker extends EventTarget {
  requests: RetouchRequest[] = []
  constructor() {
    super()
    started.push(this)
  }
  postMessage(request: RetouchRequest) {
    this.requests.push(request)
  }
  answer(answer: RetouchAnswer) {
    this.dispatchEvent(new MessageEvent('message', { data: answer }))
  }
}

/** A module of its own for each test, as it keeps its worker. */
async function fresh() {
  vi.resetModules()
  return (await import('./requests')).requestSpots
}

beforeEach(() => {
  started = []
  vi.stubGlobal('Worker', FakeWorker)
})

it('gives the worker what it asks for, and no two photos the answer of the other', async () => {
  const requestSpots = await fresh()
  const read = vi.fn(() => part(1))
  const drawn = [requestSpots(drawing, read), requestSpots(drawing, read)]
  const [worker] = started
  expect(started).toHaveLength(1)
  worker.answer({ id: 1, areas: [area, area] })
  await vi.waitFor(() => expect(worker.requests).toHaveLength(3))
  expect(worker.requests[2]).toMatchObject({ drawing, parts: [part(1), part(1)] })
  worker.answer({ id: 2, parts: [part(9)] })
  await expect(drawn[1]).resolves.toEqual([part(9)])
  expect(read).toHaveBeenCalledTimes(2)
  worker.answer({ id: 0, areas: [] })
  await vi.waitFor(() => expect(worker.requests).toHaveLength(4))
  worker.answer({ id: 3, parts: [] })
  await expect(drawn[0]).resolves.toEqual([])
})

it('fails when the module does', async () => {
  const requestSpots = await fresh()
  const drawn = requestSpots(drawing, () => part(1))
  started[0].answer({ id: 0, failed: true })
  await expect(drawn).rejects.toThrow()
})

it('starts another worker after one that could not be loaded', async () => {
  const requestSpots = await fresh()
  const drawn = requestSpots(drawing, () => part(1))
  started[0].dispatchEvent(new ErrorEvent('error', { message: 'not found' }))
  await expect(drawn).rejects.toThrow('not found')
  void requestSpots(drawing, () => part(1))
  expect(started).toHaveLength(2)
})
