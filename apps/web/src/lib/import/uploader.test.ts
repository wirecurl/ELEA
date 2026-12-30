import { afterEach, describe, expect, it, vi } from 'vitest'

import { ApiError, INSUFFICIENT_STORAGE, NETWORK_ERROR, ORIGINALS_UNAVAILABLE } from '@/lib/api/client'
import type { ImportFile } from '@/lib/api/schema.gen'
import { HOLD_MS } from '@/lib/upload/queue'
import { CHUNK_BYTES, RETRY_DELAYS_MS } from '@/lib/upload/resumable'

import { ImportUploader, type ImportTransport } from './uploader'

const IMPORT = 'an-import'

/** A file of `size` bytes that takes no memory. */
function found(path: string, size = 4) {
  const file = new File([], path.slice(path.lastIndexOf('/') + 1))
  Object.defineProperty(file, 'size', { value: size })
  return { file, path }
}

const stored = (name: string, bytes = 4, receivedBytes = bytes): ImportFile => ({
  id: `id of ${name}`,
  name,
  bytes,
  receivedBytes,
})

const offline = () => new ApiError(0, NETWORK_ERROR, 'offline')

/** A server that has `known` and takes whatever else comes, or answers small files with `addWhole`. */
function setup(
  known: ImportFile[] = [],
  addWhole: ImportTransport['addWhole'] = async (_, { file, path }) => stored(path, file.size),
) {
  const transport = {
    files: async () => known,
    addWhole: vi.fn(addWhole),
    addInParts: vi.fn<ImportTransport['addInParts']>(async (_, { file, path }) => stored(path, file.size)),
    locationOf: (importId: string, fileId: string) => `${importId}/${fileId}`,
    remove: vi.fn<ImportTransport['remove']>(async () => undefined),
    scan: vi.fn<ImportTransport['scan']>(async () => undefined),
  }
  const waits: number[] = []
  const uploader = new ImportUploader(transport, async (ms) => void waits.push(ms))
  running.push(uploader)
  return { transport, uploader, waits }
}

const running: ImportUploader[] = []

afterEach(() => {
  for (const uploader of running.splice(0)) uploader.stop()
})

const sent = (add: { mock: { calls: Parameters<ImportTransport['addWhole']>[] } }) =>
  add.mock.calls.map(([, { path }]) => path)

describe('ImportUploader', () => {
  it('sends every file, large ones in parts, and then has the server look through them', async () => {
    const { transport, uploader } = setup()
    uploader.add(IMPORT, [found('a.jpg'), found('part 1.zip', CHUNK_BYTES + 1), found('part 2.zip', CHUNK_BYTES)])
    expect(uploader.current()).toMatchObject({ active: true, files: 3, filesDone: 0, bytes: 2 * CHUNK_BYTES + 5 })

    await vi.waitFor(() => expect(uploader.current()).toBeUndefined())
    expect(sent(transport.addWhole)).toEqual(['a.jpg', 'part 2.zip'])
    expect(transport.addInParts.mock.calls.map(([, { path }]) => path)).toEqual(['part 1.zip'])
    expect(transport.scan.mock.calls).toEqual([[IMPORT]])
  })

  it('goes on where an earlier visit stopped', async () => {
    const { transport, uploader } = setup([
      stored('whole.zip', 50 * CHUNK_BYTES),
      stored('half.zip', 50 * CHUNK_BYTES, 20 * CHUNK_BYTES),
      stored('small and cut.jpg', 9, 0),
    ])
    uploader.add(IMPORT, [
      found('whole.zip', 50 * CHUNK_BYTES),
      found('half.zip', 50 * CHUNK_BYTES),
      found('small and cut.jpg', 9),
      found('new.jpg'),
    ])

    await vi.waitFor(() => expect(transport.scan).toHaveBeenCalled())
    expect(sent(transport.addWhole)).toEqual(['new.jpg'])
    expect(transport.addInParts.mock.calls.map(([, { path }, { location }]) => [path, location])).toEqual([
      ['half.zip', `${IMPORT}/id of half.zip`],
      ['small and cut.jpg', `${IMPORT}/id of small and cut.jpg`],
    ])
    expect(transport.remove).not.toHaveBeenCalled()
  })

  it('replaces a file of the same name with another size', async () => {
    const { transport, uploader } = setup([stored('a.zip', 7)])
    uploader.add(IMPORT, [found('a.zip', 8)])

    await vi.waitFor(() => expect(transport.scan).toHaveBeenCalled())
    expect(transport.remove.mock.calls[0]?.slice(0, 2)).toEqual([IMPORT, 'id of a.zip'])
    expect(sent(transport.addWhole)).toEqual(['a.zip'])
  })

  it('tries again when the connection drops, and takes a file whose answer was lost as there', async () => {
    const answers = [offline(), new ApiError(409, 'import_file_exists', 'there')]
    const { transport, uploader, waits } = setup([], async () => {
      throw answers.shift() ?? new Error('sent too often')
    })
    uploader.add(IMPORT, [found('a.jpg')])

    await vi.waitFor(() => expect(transport.scan).toHaveBeenCalled())
    expect(waits).toEqual([RETRY_DELAYS_MS[0]])
  })

  it.each([
    [INSUFFICIENT_STORAGE, 'space'],
    [ORIGINALS_UNAVAILABLE, 'originals'],
  ])('waits while the server takes nothing and says why: %s', async (code, trouble) => {
    const answers = [new ApiError(507, code, 'nothing')]
    let goOn = () => {}
    const waited: number[] = []
    const transport = setup([], async (_, { path }) => {
      const answer = answers.shift()
      if (answer) throw answer
      return stored(path)
    }).transport
    const uploader = new ImportUploader(transport, (ms) => {
      waited.push(ms)
      return new Promise((resolve) => (goOn = resolve))
    })
    running.push(uploader)
    uploader.add(IMPORT, [found('a.jpg')])

    await vi.waitFor(() => expect(uploader.current()?.trouble).toBe(trouble))
    expect(waited).toEqual([HOLD_MS])
    goOn()
    await vi.waitFor(() => expect(transport.scan).toHaveBeenCalled())
  })

  it('names files that failed, sends the others, and does not look through the files without them', async () => {
    const tooLarge = new ApiError(413, 'payload_too_large', 'large')
    let refuse = true
    const { transport, uploader } = setup([], async (_, { path }) => {
      if (refuse && path === 'large.jpg') throw tooLarge
      return stored(path)
    })
    uploader.add(IMPORT, [found('large.jpg'), found('b.jpg'), found('c.jpg'), found('d.jpg')])

    await vi.waitFor(() => expect(uploader.current()?.active).toBe(false))
    expect(uploader.current()).toMatchObject({ filesDone: 3, failed: [{ path: 'large.jpg', error: tooLarge }] })
    expect(transport.scan).not.toHaveBeenCalled()

    refuse = false
    uploader.retry()
    expect(uploader.current()).toMatchObject({ active: true, files: 1, failed: [] })
    await vi.waitFor(() => expect(transport.scan).toHaveBeenCalledOnce())
  })

  it('keeps what failed when other files are added afterwards', async () => {
    const refused = new Set(['a.jpg'])
    const { transport, uploader } = setup([], async (_, { path }) => {
      if (refused.delete(path)) throw new ApiError(400, 'invalid_request', 'cut')
      return stored(path)
    })
    uploader.add(IMPORT, [found('a.jpg')])
    await vi.waitFor(() => expect(uploader.current()?.active).toBe(false))

    uploader.add(IMPORT, [found('b.jpg')])
    expect(uploader.current()).toMatchObject({ files: 2, bytes: 8 })
    await vi.waitFor(() => expect(transport.scan).toHaveBeenCalledOnce())
  })

  it('ends as a whole when the import is gone', async () => {
    const gone = new ApiError(404, 'import_not_found', 'gone')
    const add = vi.fn<ImportTransport['addWhole']>(async () => {
      throw gone
    })
    const { transport, uploader } = setup([], add)
    uploader.add(
      IMPORT,
      Array.from({ length: 20 }, (_, i) => found(`${i}.jpg`)),
    )

    await vi.waitFor(() => expect(uploader.current()?.active).toBe(false))
    expect(uploader.current()).toMatchObject({ error: gone, failed: [] })
    expect(add.mock.calls.length).toBeLessThanOrEqual(3)
    expect(transport.scan).not.toHaveBeenCalled()
  })

  it('takes files added while others go up, but none twice', async () => {
    let arrive = () => {}
    const { transport, uploader } = setup([], async (_, { path }) => {
      if (path === 'a.jpg') await new Promise<void>((resolve) => (arrive = resolve))
      return stored(path)
    })
    uploader.add(IMPORT, [found('a.jpg')])
    await vi.waitFor(() => expect(uploader.current()?.current).toBe('a.jpg'))
    uploader.add(IMPORT, [found('a.jpg'), found('b.jpg')])
    expect(uploader.current()).toMatchObject({ files: 2, bytes: 8 })
    arrive()

    await vi.waitFor(() => expect(transport.scan).toHaveBeenCalledOnce())
    expect(uploader.current()).toBeUndefined()
  })

  it('stops at once and sends nothing more', async () => {
    let signal: AbortSignal | undefined
    const { transport, uploader } = setup([], (_, __, ___, given) => {
      signal = given
      return new Promise((_resolve, reject) => {
        given.addEventListener('abort', () => reject(given.reason))
      })
    })
    uploader.add(IMPORT, [found('a.jpg'), found('b.jpg'), found('c.jpg'), found('d.jpg')])
    await vi.waitFor(() => expect(signal).toBeDefined())
    uploader.stop()

    expect(signal?.aborted).toBe(true)
    expect(uploader.current()).toBeUndefined()
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(uploader.current()).toBeUndefined()
    expect(transport.scan).not.toHaveBeenCalled()
  })
})
