import { beforeEach, expect, it, vi } from 'vitest'

import type { Drawing } from './module'
import type { DetailAnswer, DetailRequest } from './requests'

const drawing = (value: number): Drawing => ({
  sharpness: 50,
  radius: 1,
  protection: 30,
  noise: 0,
  colorNoise: 0,
  scale: 1,
  picture: { data: new Uint8ClampedArray(4).fill(value), width: 1, height: 1 },
})

let started: FakeWorker[] = []
/** Answers when a test says so. */
class FakeWorker extends EventTarget {
  requests: DetailRequest[] = []
  constructor() {
    super()
    started.push(this)
  }
  postMessage(request: DetailRequest) {
    this.requests.push(request)
  }
  answer(answer: DetailAnswer) {
    this.dispatchEvent(new MessageEvent('message', { data: answer }))
  }
}

/** A module of its own for each test, as it keeps its workers. */
async function fresh(cores: number) {
  vi.resetModules()
  vi.spyOn(navigator, 'hardwareConcurrency', 'get').mockReturnValue(cores)
  return (await import('./requests')).requestDetail
}

beforeEach(() => {
  started = []
  vi.stubGlobal('Worker', FakeWorker)
})

it('starts as many workers as there is to do at once, but leaves the page a core', async () => {
  const requestDetail = await fresh(3)
  const drawn = [1, 2, 3].map((value) => requestDetail(drawing(value)))
  expect(started.map(({ requests }) => requests.length)).toEqual([2, 1])
  started[0].answer({ id: 1, data: new Uint8ClampedArray(4).fill(30) })
  await expect(drawn[2]).resolves.toEqual(new Uint8ClampedArray(4).fill(30))
  started[1].answer({ id: 0, data: new Uint8ClampedArray(4).fill(20) })
  await expect(drawn[1]).resolves.toEqual(new Uint8ClampedArray(4).fill(20))
  started[0].answer({ id: 0, data: new Uint8ClampedArray(4).fill(10) })
  await expect(drawn[0]).resolves.toEqual(new Uint8ClampedArray(4).fill(10))
  void requestDetail(drawing(4))
  expect(started[0].requests).toHaveLength(3)
})

it('goes on with a single core, and with many starts only a few workers', async () => {
  const alone = await fresh(1)
  for (let index = 0; index < 3; index += 1) void alone(drawing(index))
  expect(started).toHaveLength(1)
  const many = await fresh(64)
  for (let index = 0; index < 20; index += 1) void many(drawing(index))
  expect(started).toHaveLength(1 + 4)
})

it('fails when the module does, and tries again with the next picture', async () => {
  const requestDetail = await fresh(2)
  const drawn = requestDetail(drawing(1))
  started[0].answer({ id: 0, failed: true })
  await expect(drawn).rejects.toThrow()
  const lost = requestDetail(drawing(1))
  started[0].dispatchEvent(new ErrorEvent('error', { message: 'not found' }))
  await expect(lost).rejects.toThrow('not found')
  void requestDetail(drawing(1))
  expect(started).toHaveLength(2)
})
