import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  ApiError,
  INSUFFICIENT_STORAGE,
  INVALID_RESPONSE,
  NETWORK_ERROR,
  ORIGINALS_UNAVAILABLE,
} from '@/lib/api/client'
import type { Uploaded } from '@/lib/api/schema.gen'

import type { ResumableCallbacks } from './api'
import { HOLD_MS, summarize, type UploadItem, type UploadMemory, UploadQueue, type UploadTransport } from './queue'
import { fileKey } from './saved'

const LARGE = 1000

interface Pending {
  file: File
  signal: AbortSignal
  callbacks?: ResumableCallbacks
  resolve: (uploaded: Uploaded) => void
  reject: (error: unknown) => void
}

/** A transport whose uploads wait until the test settles them. */
function fakeTransport() {
  const pending: Pending[] = []
  const wait = (file: File, signal: AbortSignal, callbacks?: ResumableCallbacks) =>
    new Promise<Uploaded>((resolve, reject) => {
      pending.push({ file, signal, callbacks, resolve, reject })
      signal.addEventListener('abort', () => reject(signal.reason))
    })
  const transport = {
    sha256: vi.fn<UploadTransport['sha256']>(async (file) => `hash-of-${file.name}`),
    isKnown: vi.fn<UploadTransport['isKnown']>(async () => false),
    uploadPlain: vi.fn<UploadTransport['uploadPlain']>(async (file, _onProgress, signal) => wait(file, signal)),
    uploadInParts: vi.fn<UploadTransport['uploadInParts']>(async (file, callbacks) =>
      wait(file, callbacks.signal, callbacks),
    ),
    cancelUpload: vi.fn<UploadTransport['cancelUpload']>(async () => undefined),
  } satisfies UploadTransport
  return { transport, pending }
}

const file = (name: string, size = 10) => new File([new Uint8Array(size)], name, { type: 'image/jpeg' })
const created = (assetId: string): Uploaded => ({ assetId, outcome: 'created' })

/** A memory of resumable uploads that the test can read. */
function fakeMemory(remembered: Record<string, string | { location: string; albumId: string }> = {}) {
  const saved = new Map<string, { location: string; offset: number; albumId?: string }>(
    Object.entries(remembered).map(([key, entry]) => [
      key,
      typeof entry === 'string' ? { location: entry, offset: 0 } : { ...entry, offset: 0 },
    ]),
  )
  const memory = {
    find: (file: File) => saved.get(fileKey(file)),
    save: (file: File, location: string, offset: number, albumId?: string) =>
      void saved.set(fileKey(file), { location, offset, albumId }),
    forget: (key: string) => void saved.delete(key),
  } satisfies UploadMemory
  return { memory, saved }
}

function setup(concurrency = 3, memory?: UploadMemory) {
  const { transport, pending } = fakeTransport()
  const queue = new UploadQueue({ transport, memory, concurrency, largeFileBytes: LARGE })
  const settled = () => new Promise((resolve) => setTimeout(resolve, 0))
  const statuses = () => queue.items().map((item) => `${item.name}:${item.status}`)
  return { queue, transport, pending, settled, statuses }
}

afterEach(() => {
  vi.useRealTimers()
})

describe('UploadQueue', () => {
  it('runs at most as many uploads at once as it may, and starts the next as one finishes', async () => {
    const { queue, pending, settled, statuses } = setup(3)
    queue.add(['a', 'b', 'c', 'd', 'e'].map((name) => file(name)))
    await settled()

    expect(pending.map((call) => call.file.name)).toEqual(['a', 'b', 'c'])
    expect(statuses()).toEqual(['a:uploading', 'b:uploading', 'c:uploading', 'd:waiting', 'e:waiting'])

    pending[1]?.resolve(created('B'))
    await settled()

    expect(pending.map((call) => call.file.name)).toEqual(['a', 'b', 'c', 'd'])
    expect(statuses()).toEqual(['a:uploading', 'b:added', 'c:uploading', 'd:uploading', 'e:waiting'])
  })

  it('skips a file the server holds already', async () => {
    const { queue, transport, settled, statuses } = setup()
    transport.isKnown.mockResolvedValue(true)

    queue.add([file('a')])
    await settled()

    expect(transport.isKnown).toHaveBeenCalledWith(expect.objectContaining({ name: 'a' }), 'hash-of-a')
    expect(transport.uploadPlain).not.toHaveBeenCalled()
    expect(statuses()).toEqual(['a:present'])
    expect(queue.items()[0]?.sent).toBe(10)
  })

  it('uploads without the check where the browser cannot hash', async () => {
    const { queue, transport, pending, settled } = setup()
    transport.sha256.mockResolvedValue(undefined)

    queue.add([file('a')])
    await settled()

    expect(transport.isKnown).not.toHaveBeenCalled()
    expect(pending).toHaveLength(1)
  })

  it('uploads into an album without the check, keeping the asset each file became', async () => {
    const { queue, transport, pending, settled, statuses } = setup()
    transport.isKnown.mockResolvedValue(true)

    queue.add([file('a'), file('b', LARGE + 1)], 'album')
    await settled()
    expect(transport.sha256).not.toHaveBeenCalled()
    expect(transport.isKnown).not.toHaveBeenCalled()
    pending[0]?.resolve(created('A'))
    pending[1]?.resolve({ assetId: 'B', outcome: 'alreadyPresent' })
    await settled()

    expect(statuses()).toEqual(['a:added', 'b:present'])
    expect(queue.items().map(({ albumId, assetId }) => ({ albumId, assetId }))).toEqual([
      { albumId: 'album', assetId: 'A' },
      { albumId: 'album', assetId: 'B' },
    ])
  })

  describe('uploads into albums', () => {
    it('hands out the assets of an album once none of its uploads runs, each once', async () => {
      const { queue, pending, settled } = setup()
      queue.add([file('a'), file('b')], 'album')
      await settled()

      pending[0]?.resolve(created('A'))
      await settled()
      expect(queue.takeReadyAlbums()).toEqual([])
      pending[1]?.resolve({ assetId: 'B', outcome: 'alreadyPresent' })
      await settled()

      expect(queue.takeReadyAlbums()).toEqual([{ albumId: 'album', assetIds: ['A', 'B'] }])
      expect(queue.takeReadyAlbums()).toEqual([])
    })

    it('keeps the finished assets when the finished uploads are cleared from the list', async () => {
      const { queue, pending, settled } = setup()
      queue.add([file('a'), file('b')], 'album')
      await settled()

      pending[0]?.resolve(created('A'))
      await settled()
      queue.clearFinished()
      pending[1]?.resolve(created('B'))
      await settled()

      expect(queue.takeReadyAlbums()).toEqual([{ albumId: 'album', assetIds: ['A', 'B'] }])
    })

    it('treats albums apart, and leaves plain uploads out', async () => {
      const { queue, pending, settled } = setup()
      queue.add([file('a')], 'lake')
      queue.add([file('b')], 'garden')
      queue.add([file('c')])
      await settled()

      pending[1]?.resolve(created('B'))
      pending[2]?.resolve(created('C'))
      await settled()
      expect(queue.takeReadyAlbums()).toEqual([{ albumId: 'garden', assetIds: ['B'] }])
      pending[0]?.resolve(created('A'))
      await settled()

      expect(queue.takeReadyAlbums()).toEqual([{ albumId: 'lake', assetIds: ['A'] }])
    })

    it('hands out the others when an upload fails, and the failed one once it went through on a retry', async () => {
      const { queue, pending, settled } = setup()
      queue.add([file('a'), file('b')], 'album')
      await settled()

      pending[0]?.resolve(created('A'))
      pending[1]?.reject(new ApiError(415, 'unsupported_media', 'no'))
      await settled()
      expect(queue.takeReadyAlbums()).toEqual([{ albumId: 'album', assetIds: ['A'] }])

      const failed = queue.items()[1]
      if (!failed) throw new Error('no failed upload')
      queue.retry(failed.id)
      await settled()
      expect(queue.takeReadyAlbums()).toEqual([])
      pending[2]?.resolve(created('B'))
      await settled()

      expect(queue.takeReadyAlbums()).toEqual([{ albumId: 'album', assetIds: ['B'] }])
    })

    it('leaves a cancelled upload out and stops waiting for it', async () => {
      const { queue, pending, settled } = setup()
      queue.add([file('a'), file('b')], 'album')
      await settled()

      pending[0]?.resolve(created('A'))
      await settled()
      const running = queue.items()[1]
      if (!running) throw new Error('no running upload')
      queue.cancel(running.id)
      await settled()

      expect(queue.takeReadyAlbums()).toEqual([{ albumId: 'album', assetIds: ['A'] }])
    })

    it('keeps the album of a resumable upload for when it is continued on another page', async () => {
      const big = file('big.mov', LARGE + 1)
      const { memory, saved } = fakeMemory()
      const first = setup(3, memory)
      first.queue.add([big], 'album')
      await first.settled()
      first.pending[0]?.callbacks?.onLocation('/api/uploads/u1')
      expect(saved.get(fileKey(big))).toMatchObject({ location: '/api/uploads/u1', albumId: 'album' })

      const second = setup(3, memory)
      second.queue.add([big])
      await second.settled()
      second.pending[0]?.resolve(created('BIG'))
      await second.settled()

      expect(second.pending[0]?.callbacks?.location).toBe('/api/uploads/u1')
      expect(second.queue.takeReadyAlbums()).toEqual([{ albumId: 'album', assetIds: ['BIG'] }])
    })
  })

  it('sends a large file in resumable parts without hashing it', async () => {
    const { queue, transport, pending, settled, statuses } = setup()

    queue.add([file('big.mov', LARGE + 1)])
    await settled()
    pending[0]?.callbacks?.onProgress(400)

    expect(transport.sha256).not.toHaveBeenCalled()
    expect(transport.uploadInParts).toHaveBeenCalledTimes(1)
    expect(queue.items()[0]?.sent).toBe(400)
    pending[0]?.callbacks?.onRetry()
    expect(statuses()).toEqual(['big.mov:resuming'])
  })

  it('reports files that were added, not those the library held already', async () => {
    const { queue, pending, settled, statuses } = setup()
    const listener = vi.fn<(uploaded: Uploaded) => void>()
    queue.onUploaded(listener)

    queue.add([file('a'), file('b'), file('c')])
    await settled()
    pending[0]?.resolve(created('A'))
    pending[1]?.resolve({ assetId: 'B', outcome: 'extended' })
    pending[2]?.resolve({ assetId: 'C', outcome: 'alreadyPresent' })
    await settled()

    expect(listener.mock.calls.map(([uploaded]) => uploaded.assetId)).toEqual(['A', 'B'])
    expect(statuses()).toEqual(['a:added', 'b:added', 'c:present'])
  })

  it('keeps a failed upload with its error and tries it again on request, continuing a resumable one', async () => {
    const { queue, transport, pending, settled, statuses } = setup()
    queue.add([file('big.mov', LARGE + 1)])
    await settled()
    pending[0]?.callbacks?.onLocation('/api/uploads/u1')
    const failure = new ApiError(0, NETWORK_ERROR, 'no answer')
    pending[0]?.reject(failure)
    await settled()

    expect(statuses()).toEqual(['big.mov:failed'])
    expect(queue.items()[0]?.error).toBe(failure)

    queue.retry(queue.items()[0]?.id ?? '')
    await settled()

    expect(transport.uploadInParts).toHaveBeenCalledTimes(2)
    expect(pending[1]?.callbacks?.location).toBe('/api/uploads/u1')
    pending[1]?.resolve(created('A'))
    await settled()
    expect(statuses()).toEqual(['big.mov:added'])
  })

  it('starts a resumable upload over when the server cannot continue it', async () => {
    const { queue, pending, settled } = setup()
    queue.add([file('big.mov', LARGE + 1)])
    await settled()
    pending[0]?.callbacks?.onLocation('/api/uploads/u1')
    pending[0]?.reject(new ApiError(404, 'upload_not_found', 'gone'))
    await settled()

    queue.retry(queue.items()[0]?.id ?? '')
    await settled()

    expect(pending[1]?.callbacks?.location).toBeUndefined()
  })

  it('remembers a resumable upload with each offset the server confirms, and forgets it once done', async () => {
    const { memory, saved } = fakeMemory()
    const { queue, pending, settled } = setup(3, memory)
    const big = file('big.mov', LARGE + 1)
    queue.add([big, file('small.jpg')])
    await settled()

    pending[0]?.callbacks?.onLocation('/api/uploads/u1')
    expect(saved.get(fileKey(big))).toEqual({ location: '/api/uploads/u1', offset: 0 })
    pending[0]?.callbacks?.onOffset(500)
    expect(saved.get(fileKey(big))).toEqual({ location: '/api/uploads/u1', offset: 500 })
    expect(saved.size).toBe(1)

    pending[0]?.resolve(created('A'))
    await settled()
    expect(saved.size).toBe(0)
  })

  it('continues a remembered upload when the same file is added again', async () => {
    const big = file('big.mov', LARGE + 1)
    const { memory } = fakeMemory({ [fileKey(big)]: '/api/uploads/u1' })
    const { queue, transport, pending, settled } = setup(3, memory)

    queue.add([big])
    await settled()

    expect(pending[0]?.callbacks?.location).toBe('/api/uploads/u1')
    expect(transport.uploadInParts).toHaveBeenCalledTimes(1)
  })

  it('starts a remembered upload afresh once when the server no longer has it', async () => {
    const big = file('big.mov', LARGE + 1)
    const { memory, saved } = fakeMemory({ [fileKey(big)]: '/api/uploads/u1' })
    const { queue, pending, settled, statuses } = setup(3, memory)
    queue.add([big])
    await settled()

    pending[0]?.reject(new ApiError(404, INVALID_RESPONSE, 'HTTP 404 without an error body'))
    await settled()

    expect(saved.size).toBe(0)
    expect(pending[1]?.callbacks?.location).toBeUndefined()
    expect(statuses()).toEqual(['big.mov:uploading'])

    pending[1]?.callbacks?.onLocation('/api/uploads/u2')
    pending[1]?.reject(new ApiError(404, 'upload_not_found', 'gone'))
    await settled()
    expect(statuses()).toEqual(['big.mov:failed'])
    expect(saved.size).toBe(0)
  })

  it('keeps a remembered upload through a connection failure but forgets one that fails for good', async () => {
    const { memory, saved } = fakeMemory()
    const { queue, pending, settled } = setup(3, memory)
    queue.add([file('a.mov', LARGE + 1), file('b.mov', LARGE + 2)])
    await settled()
    pending[0]?.callbacks?.onLocation('/api/uploads/u1')
    pending[1]?.callbacks?.onLocation('/api/uploads/u2')

    pending[0]?.reject(new ApiError(0, NETWORK_ERROR, 'no answer'))
    pending[1]?.reject(new ApiError(415, 'unsupported_media', 'no'))
    await settled()

    expect([...saved.values()].map(({ location }) => location)).toEqual(['/api/uploads/u1'])
  })

  it('forgets a cancelled upload', async () => {
    const big = file('big.mov', LARGE + 1)
    const { memory, saved } = fakeMemory({ [fileKey(big)]: '/api/uploads/u1' })
    const { queue, transport, settled } = setup(3, memory)
    queue.add([big])
    await settled()

    queue.cancel(queue.items()[0]?.id ?? '')
    await settled()

    expect(saved.size).toBe(0)
    expect(transport.cancelUpload).toHaveBeenCalledWith('/api/uploads/u1')
  })

  it('cancels a running upload: stops it, drops it on the server and starts the next', async () => {
    const { queue, transport, pending, settled, statuses } = setup(1)
    queue.add([file('big.mov', LARGE + 1), file('b')])
    await settled()
    pending[0]?.callbacks?.onLocation('/api/uploads/u1')

    queue.cancel(queue.items()[0]?.id ?? '')
    await settled()

    expect(pending[0]?.signal.aborted).toBe(true)
    expect(transport.cancelUpload).toHaveBeenCalledWith('/api/uploads/u1')
    expect(statuses()).toEqual(['b:uploading'])
  })

  it('cancels a waiting upload before it starts', async () => {
    const { queue, transport, settled, statuses } = setup(1)
    queue.add([file('a'), file('b')])
    await settled()

    queue.cancel(queue.items()[1]?.id ?? '')
    await settled()

    expect(statuses()).toEqual(['a:uploading'])
    expect(transport.uploadPlain).toHaveBeenCalledTimes(1)
    expect(transport.cancelUpload).not.toHaveBeenCalled()
  })

  describe.each([INSUFFICIENT_STORAGE, ORIGINALS_UNAVAILABLE])('while the server takes nothing: %s', (code) => {
    const full = () => new ApiError(507, code, 'full')

    it('holds the files and starts no others, then goes on by itself where it stopped', async () => {
      vi.useFakeTimers()
      const { memory, saved } = fakeMemory()
      const { queue, transport, pending, statuses } = setup(1, memory)
      const large = file('a', LARGE + 1)
      queue.add([large, file('b')])
      await vi.advanceTimersByTimeAsync(0)
      pending[0]?.callbacks?.onLocation('/api/uploads/u1')
      pending[0]?.callbacks?.onProgress(LARGE)
      pending[0]?.reject(full())
      await vi.advanceTimersByTimeAsync(HOLD_MS - 1)

      expect(statuses()).toEqual(['a:held', 'b:waiting'])
      expect(queue.items()[0]).toMatchObject({ sent: LARGE, error: { code } })
      expect(saved.get(fileKey(large))?.location).toBe('/api/uploads/u1')
      expect(summarize(queue.items())).toMatchObject({ failed: 0, active: 2 })

      await vi.advanceTimersByTimeAsync(1)
      expect(statuses()).toEqual(['a:uploading', 'b:waiting'])
      expect(queue.items()[0]?.error).toBeUndefined()
      expect(transport.uploadInParts.mock.lastCall?.[1].location).toBe('/api/uploads/u1')
    })

    it('tries again at once when asked to, and when more files are added', async () => {
      const { queue, transport, pending, settled, statuses } = setup(2)
      queue.add([file('a'), file('b')])
      await settled()
      for (const [, onProgress] of transport.uploadPlain.mock.calls) onProgress(10)
      for (const upload of pending.splice(0)) upload.reject(full())
      await settled()
      expect(statuses()).toEqual(['a:held', 'b:held'])
      expect(summarize(queue.items()).progress).toBe(0)

      queue.retry(queue.items()[1]?.id ?? '')
      await settled()
      expect(statuses()).toEqual(['a:uploading', 'b:uploading'])

      for (const upload of pending.splice(0)) upload.reject(full())
      await settled()
      queue.add([file('c')])
      await settled()
      expect(statuses()).toEqual(['a:uploading', 'b:uploading', 'c:waiting'])
    })

    it('hands out the assets of an album without those held', async () => {
      const { queue, pending, settled } = setup()
      queue.add([file('a'), file('b')], 'album')
      await settled()
      pending[0]?.resolve(created('A'))
      pending[1]?.reject(full())
      await settled()

      expect(queue.takeReadyAlbums()).toEqual([{ albumId: 'album', assetIds: ['A'] }])
    })
  })

  it('ignores a retry of an upload that has not failed', async () => {
    const { queue, transport, settled } = setup()
    queue.add([file('a')])
    await settled()

    queue.retry(queue.items()[0]?.id ?? '')
    queue.retry('unknown')
    await settled()

    expect(transport.uploadPlain).toHaveBeenCalledTimes(1)
  })

  it('clears the finished uploads and cancels all others', async () => {
    const { queue, pending, settled, statuses } = setup(2)
    queue.add([file('a'), file('b'), file('c'), file('d')])
    await settled()
    pending[0]?.resolve(created('A'))
    pending[1]?.reject(new ApiError(415, 'unsupported_media', 'no'))
    await settled()

    queue.clearFinished()
    expect(statuses()).toEqual(['b:failed', 'c:uploading', 'd:uploading'])

    queue.cancelAll()
    await settled()
    expect(statuses()).toEqual([])
  })

  it('tells subscribers about every change with a new list, until they unsubscribe', async () => {
    const { queue, settled } = setup()
    const listener = vi.fn()
    const unsubscribe = queue.subscribe(listener)
    const before = queue.items()

    queue.add([])
    expect(listener).not.toHaveBeenCalled()
    queue.add([file('a')])
    expect(listener).toHaveBeenCalled()
    expect(queue.items()).not.toBe(before)

    unsubscribe()
    listener.mockClear()
    queue.add([file('b')])
    await settled()
    expect(listener).not.toHaveBeenCalled()
  })
})

describe('summarize', () => {
  const item = (status: UploadItem['status'], size: number, sent = 0): UploadItem => ({
    id: status,
    key: status,
    name: status,
    size,
    status,
    sent,
  })

  it('counts by outcome and measures progress by bytes, leaving failed files out', () => {
    expect(
      summarize([item('added', 100), item('present', 100), item('uploading', 200, 50), item('failed', 1000, 10)]),
    ).toEqual({ total: 4, finished: 2, present: 1, failed: 1, active: 1, progress: 250 / 400 })
  })

  it('is complete for nothing to upload', () => {
    expect(summarize([]).progress).toBe(1)
  })
})
