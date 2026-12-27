import { beforeEach, expect, it, vi } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import { smallPicture } from '@/lib/color/painter'

import { PatchSearch, type SearchAnswer, type SearchRequest } from './search'

vi.mock('@/lib/color/painter')

const spot: RetouchSpot = { radius: 0.01, pieces: [{ points: [[0.4, 0.3]], from: [0.1, 0] }] }
const stroke = { radius: 0.01, points: [[0.4, 0.3]], others: [] }
const full = { width: 6000, height: 4000 }

let started: FakeWorker[] = []
class FakeWorker extends EventTarget {
  requests: SearchRequest[] = []
  terminate = vi.fn()
  constructor() {
    super()
    started.push(this)
  }
  postMessage(request: SearchRequest) {
    this.requests.push(request)
  }
  answer(answer: SearchAnswer) {
    this.dispatchEvent(new MessageEvent('message', { data: answer }))
  }
}

beforeEach(() => {
  started = []
  vi.stubGlobal('Worker', FakeWorker)
  vi.mocked(smallPicture)
    .mockReset()
    .mockImplementation(() => new ImageData(6, 4))
})

const asked = (count: number) => vi.waitFor(() => expect(started.at(-1)?.requests).toHaveLength(count))

it('gives the worker the photo once, and then only strokes and spots', async () => {
  const search = new PatchSearch(new Image(), full)
  expect(started).toHaveLength(0)
  const [found, misfit] = [search.find(stroke), search.misfit(spot, [spot])]
  const [worker] = started
  expect(worker.requests).toMatchObject([{ id: 0, full }])
  worker.answer({ id: 0, found: undefined })
  await asked(3)
  expect(worker.requests.slice(1)).toEqual([
    { id: 1, stroke },
    { id: 2, spot, others: [spot] },
  ])
  worker.answer({ id: 2, misfit: 0.01 })
  worker.answer({ id: 1, found: { pieces: spot.pieces, misfit: 0.02 } })
  await expect(misfit).resolves.toBe(0.01)
  await expect(found).resolves.toEqual({ pieces: spot.pieces, misfit: 0.02 })
  expect(smallPicture).toHaveBeenCalledOnce()
  search.end()
  expect(worker.terminate).toHaveBeenCalledOnce()
})

it('gives another worker the photo again', async () => {
  const search = new PatchSearch(new Image(), full)
  const lost = search.find(stroke)
  started[0].dispatchEvent(new ErrorEvent('error', { message: 'not found' }))
  await expect(lost).rejects.toThrow('not found')
  const found = search.find(stroke)
  started[1].answer({ id: 1, found: undefined })
  await asked(2)
  started[1].answer({ id: 2, found: undefined })
  await expect(found).resolves.toBeUndefined()

  const failed = search.find(stroke)
  await asked(3)
  started[1].answer({ id: 3, failed: true })
  await expect(failed).rejects.toThrow()
})

it('fails when the photo cannot be read', async () => {
  vi.mocked(smallPicture).mockReturnValue(undefined)
  await expect(new PatchSearch(new Image(), full).find(stroke)).rejects.toThrow()
})
