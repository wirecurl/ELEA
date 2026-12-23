import { afterEach, describe, expect, it, vi } from 'vitest'

import { ApiError, INSUFFICIENT_STORAGE, NETWORK_ERROR } from '@/lib/api/client'
import type { Uploaded } from '@/lib/api/schema.gen'

import {
  CHUNK_BYTES,
  recoverable,
  RETRY_DELAYS_MS,
  type ResumableOptions,
  type ResumableServer,
  sleep,
  uploadResumable,
} from './resumable'

const LOCATION = '/api/uploads/u1'
const ANSWER: Uploaded = { assetId: 'asset-1', outcome: 'created' }
const network = () => new ApiError(0, NETWORK_ERROR, 'no answer')

/** A server that keeps the bytes it receives; `breakAppend` makes an append break off after some of its bytes. */
function fakeServer() {
  const state = {
    received: 0,
    finished: false,
    appends: [] as { offset: number; size: number; last: boolean }[],
    heads: 0,
    breakAppend: undefined as
      ((call: number, size: number) => { keep: number; error: unknown } | undefined) | undefined,
  }
  const server: ResumableServer<Uploaded> = {
    create: vi.fn<ResumableServer<Uploaded>['create']>(async () => LOCATION),
    append: vi.fn<ResumableServer<Uploaded>['append']>(async (location, offset, part, last, onProgress) => {
      expect(location).toBe(LOCATION)
      state.appends.push({ offset, size: part.size, last })
      if (state.finished && offset === state.received) return { uploaded: ANSWER }
      if (offset !== state.received) throw new ApiError(409, 'upload_offset_mismatch', 'wrong offset')
      const broken = state.breakAppend?.(state.appends.length, part.size)
      if (broken) {
        state.received += broken.keep
        onProgress(broken.keep)
        throw broken.error
      }
      state.received += part.size
      onProgress(part.size)
      if (!last) return { offset: state.received }
      state.finished = true
      return { uploaded: ANSWER }
    }),
    offset: vi.fn<ResumableServer<Uploaded>['offset']>(async () => {
      state.heads += 1
      return state.received
    }),
  }
  return { server, state }
}

function options(overrides: Partial<ResumableOptions> = {}) {
  const slept: number[] = []
  const progress: number[] = []
  const located: string[] = []
  const offsets: number[] = []
  const opts: ResumableOptions = {
    onLocation: (location) => located.push(location),
    onOffset: (offset) => offsets.push(offset),
    onProgress: (sent) => progress.push(sent),
    onRetry: vi.fn(),
    signal: new AbortController().signal,
    sleep: async (ms) => void slept.push(ms),
    ...overrides,
  }
  return { opts, slept, progress, located, offsets }
}

const file = (size: number) => new Blob([new Uint8Array(size)])

afterEach(() => {
  vi.useRealTimers()
})

describe('uploadResumable', () => {
  it('creates the upload and appends it in parts, the last one completing it', async () => {
    const { server, state } = fakeServer()
    const { opts, located, progress, slept, offsets } = options()
    const size = 2 * CHUNK_BYTES + 10

    await expect(uploadResumable(file(size), server, opts)).resolves.toEqual(ANSWER)

    expect(located).toEqual([LOCATION])
    expect(offsets).toEqual([CHUNK_BYTES, 2 * CHUNK_BYTES])
    expect(state.appends).toEqual([
      { offset: 0, size: CHUNK_BYTES, last: false },
      { offset: CHUNK_BYTES, size: CHUNK_BYTES, last: false },
      { offset: 2 * CHUNK_BYTES, size: 10, last: true },
    ])
    expect(state.heads).toBe(0)
    expect(slept).toEqual([])
    expect(progress.at(-1)).toBe(size)
  })

  it('continues from the offset the server holds after a connection breaks off mid-part', async () => {
    const { server, state } = fakeServer()
    state.breakAppend = (call) => (call === 2 ? { keep: 1000, error: network() } : undefined)
    const { opts, slept, progress } = options()
    const size = 2 * CHUNK_BYTES

    await expect(uploadResumable(file(size), server, opts)).resolves.toEqual(ANSWER)

    expect(state.appends.map(({ offset, size: partSize }) => [offset, partSize])).toEqual([
      [0, CHUNK_BYTES],
      [CHUNK_BYTES, CHUNK_BYTES],
      [CHUNK_BYTES + 1000, CHUNK_BYTES - 1000],
    ])
    expect(state.heads).toBe(1)
    expect(state.received).toBe(size)
    expect(slept).toEqual([RETRY_DELAYS_MS[0]])
    expect(opts.onRetry).toHaveBeenCalledTimes(1)
    expect(progress).toContain(CHUNK_BYTES + 1000)
  })

  it('leaves it to the caller to wait for space on the server', async () => {
    const { server, state } = fakeServer()
    const full = new ApiError(507, INSUFFICIENT_STORAGE, 'full')
    state.breakAppend = () => ({ keep: 1000, error: full })
    const { opts, slept } = options()

    await expect(uploadResumable(file(CHUNK_BYTES), server, opts)).rejects.toBe(full)

    expect([slept, state.appends.length, recoverable(full)]).toEqual([[], 1, true])
  })

  it('resumes an upload created before by asking for its offset first', async () => {
    const { server, state } = fakeServer()
    state.received = CHUNK_BYTES + 5
    const { opts, located, offsets } = options({ location: LOCATION })

    await uploadResumable(file(2 * CHUNK_BYTES), server, opts)

    expect(server.create).not.toHaveBeenCalled()
    expect(located).toEqual([])
    expect(offsets).toEqual([CHUNK_BYTES + 5])
    expect(state.appends[0]).toEqual({ offset: CHUNK_BYTES + 5, size: CHUNK_BYTES - 5, last: true })
  })

  it('asks for the lost answer to the last part again with an empty append', async () => {
    const { server, state } = fakeServer()
    state.breakAppend = (call, size) => {
      if (call !== 1) return undefined
      state.finished = true
      return { keep: size, error: network() }
    }
    const { opts } = options()

    await expect(uploadResumable(file(100), server, opts)).resolves.toEqual(ANSWER)

    expect(state.appends).toEqual([
      { offset: 0, size: 100, last: true },
      { offset: 100, size: 0, last: true },
    ])
  })

  it('waits longer after each failure and gives up after the last delay', async () => {
    const { server } = fakeServer()
    vi.mocked(server.offset).mockRejectedValue(network())
    vi.mocked(server.append).mockRejectedValueOnce(network())
    const { opts, slept } = options()

    await expect(uploadResumable(file(100), server, opts)).rejects.toMatchObject({ code: NETWORK_ERROR })

    expect(slept).toEqual(RETRY_DELAYS_MS)
  })

  it('starts the delays over once a part gets through', async () => {
    const { server, state } = fakeServer()
    state.breakAppend = (call) => (call === 1 || call === 3 ? { keep: 0, error: network() } : undefined)
    const { opts, slept } = options()

    await uploadResumable(file(2 * CHUNK_BYTES), server, opts)

    expect(slept).toEqual([RETRY_DELAYS_MS[0], RETRY_DELAYS_MS[0]])
  })

  it('fails at once when asking again cannot help', async () => {
    const { server, state } = fakeServer()
    state.breakAppend = () => ({ keep: 0, error: new ApiError(404, 'upload_not_found', 'gone') })
    const { opts, slept } = options()

    await expect(uploadResumable(file(100), server, opts)).rejects.toMatchObject({ code: 'upload_not_found' })

    expect(slept).toEqual([])
  })

  it('fails when the upload cannot be created', async () => {
    const { server } = fakeServer()
    vi.mocked(server.create).mockRejectedValue(new ApiError(413, 'payload_too_large', 'too large'))
    const { opts } = options()

    await expect(uploadResumable(file(100), server, opts)).rejects.toMatchObject({ code: 'payload_too_large' })

    expect(server.append).not.toHaveBeenCalled()
  })

  it('stops when cancelled while it waits to try again', async () => {
    vi.useFakeTimers()
    const { server, state } = fakeServer()
    state.breakAppend = () => ({ keep: 0, error: network() })
    const controller = new AbortController()
    const { opts } = options({ signal: controller.signal, sleep })

    const upload = uploadResumable(file(100), server, opts)
    const outcome = upload.catch((error: unknown) => error)
    await vi.advanceTimersByTimeAsync(10)
    controller.abort(new DOMException('cancelled', 'AbortError'))

    expect(await outcome).toMatchObject({ name: 'AbortError' })
    expect(server.offset).not.toHaveBeenCalled()
  })
})

describe('recoverable', () => {
  it('holds for no answer, server errors and offsets out of step', () => {
    expect(recoverable(network())).toBe(true)
    expect(recoverable(new ApiError(503, 'invalid_response', 'x'))).toBe(true)
    expect(recoverable(new ApiError(409, 'upload_offset_mismatch', 'x'))).toBe(true)
    expect(recoverable(new ApiError(409, 'upload_superseded', 'x'))).toBe(true)
  })

  it('does not hold for answers that will not change', () => {
    for (const code of ['upload_not_found', 'payload_too_large', 'unsupported_media', 'upload_length_mismatch']) {
      expect(recoverable(new ApiError(400, code, 'x')), code).toBe(false)
    }
    expect(recoverable(new Error('boom'))).toBe(false)
  })
})

describe('sleep', () => {
  it('resolves after the time, and rejects with the reason when cancelled', async () => {
    vi.useFakeTimers()
    const done = vi.fn()
    void sleep(1000, new AbortController().signal).then(done)
    await vi.advanceTimersByTimeAsync(999)
    expect(done).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    expect(done).toHaveBeenCalled()

    const controller = new AbortController()
    const waiting = sleep(1000, controller.signal)
    controller.abort('stop')
    await expect(waiting).rejects.toBe('stop')
    await expect(sleep(1, controller.signal)).rejects.toBe('stop')
  })
})
