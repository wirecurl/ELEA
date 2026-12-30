import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError, FILE_UNREADABLE, NETWORK_ERROR } from '@/lib/api/client'
import type { ResumableCallbacks } from '@/lib/upload/api'

import { AT_ONCE, canRetry, GuestSender, type GuestTransport, REST_MS, summarize } from './sender'

const MB = 1024 * 1024
const photo = (name: string, size = 10) => new File([new Uint8Array(size)], name, { type: 'image/jpeg' })
const refusal = (status: number, code: string) => new ApiError(status, code, `test: ${code}`)

interface Sending extends ResumableCallbacks {
  batch: string
  name: string
  arrive: () => void
  fail: (error: Error) => void
}

/** A server whose answers the test gives by hand. */
function fakeServer() {
  const names: string[] = []
  const sends: Sending[] = []
  const cancelled: string[] = []
  const transport: GuestTransport = {
    begin: (name) => {
      names.push(name)
      return Promise.resolve(`batch-${names.length}`)
    },
    send: (batch, file, callbacks) =>
      new Promise((arrive, fail) => {
        sends.push({ ...callbacks, batch, name: file.name, arrive, fail })
        callbacks.signal.addEventListener('abort', () => fail(new DOMException('aborted', 'AbortError')))
      }),
    cancel: (location) => {
      cancelled.push(location)
      return Promise.resolve()
    },
  }
  return { transport, names, sends, cancelled }
}

function setup(...names: string[]) {
  const server = fakeServer()
  const sender = new GuestSender(server.transport)
  sender.choose(
    names.map((name) => photo(name)),
    MB,
  )
  const statuses = () => sender.state().items.map((item) => item.status)
  const send = (index: number) => {
    const sending = server.sends[index]
    if (!sending) throw new Error(`nothing sent as number ${index}`)
    return sending
  }
  return { ...server, sender, statuses, send }
}

/** Lets everything run that waits for no timer. */
const settle = () => vi.advanceTimersByTimeAsync(0)

beforeEach(() => {
  vi.useFakeTimers()
})

afterEach(() => {
  vi.useRealTimers()
})

describe('choosing', () => {
  it('sends nothing before the guest says so, and lists a file once', async () => {
    const { sender, statuses, names } = setup('a.jpg')
    sender.choose([photo('b.jpg'), photo('b.jpg', 11)], MB)
    const [, twin] = sender.state().items
    sender.choose([photo('b.jpg', 11)], MB)
    await settle()

    expect(statuses()).toEqual(['chosen', 'chosen', 'chosen'])
    expect(twin?.name).toBe('b.jpg')
    expect(names).toEqual([])
  })

  it('tells at once what the server would refuse, and never tries it', async () => {
    const { sender, sends } = setup()
    sender.choose(
      [photo('large.jpg', 11), photo('empty.jpg', 0), new File(['x'], 'letter.pdf', { type: 'application/pdf' })],
      10,
    )
    sender.start('Lena')
    sender.retry()
    await settle()

    expect(sender.state().items.map((item) => item.error?.code)).toEqual([
      'payload_too_large',
      'unsupported_media',
      'unsupported_media',
    ])
    expect(sender.state().items.some(canRetry)).toBe(false)
    expect(sends).toEqual([])
  })
})

describe('sending', () => {
  it('opens one batch and sends a few files at a time', async () => {
    const { sender, statuses, names, sends, send } = setup('a.jpg', 'b.jpg', 'c.jpg')
    sender.start('Lena')
    await settle()
    expect(names).toEqual(['Lena'])
    expect(sends.map(({ name, batch }) => [name, batch])).toEqual([
      ['a.jpg', 'batch-1'],
      ['b.jpg', 'batch-1'],
    ])
    expect(sends).toHaveLength(AT_ONCE)

    send(1).onProgress(5)
    expect(summarize(sender.state().items)).toMatchObject({ total: 3, sent: 0, underWay: 3, progress: 5 / 30 })
    send(1).arrive()
    await settle()
    expect(statuses()).toEqual(['sending', 'sent', 'sending'])
    expect(send(2).name).toBe('c.jpg')
  })

  it('adds what is chosen later to the same batch, and to a new one under another name', async () => {
    const { sender, names, send } = setup('a.jpg')
    sender.start('Lena')
    await settle()
    send(0).arrive()
    await settle()
    sender.choose([photo('b.jpg')], MB)
    sender.start('Lena')
    await settle()
    expect(send(1).batch).toBe('batch-1')
    send(1).arrive()
    await settle()
    sender.choose([photo('c.jpg')], MB)
    sender.start('Ole')
    await settle()

    expect(send(2).batch).toBe('batch-2')
    expect(names).toEqual(['Lena', 'Ole'])
  })

  it('does not send a file again that has arrived', () => {
    const { sender, sends } = setup('a.jpg')
    sender.choose([photo('a.jpg')], MB)
    expect(sender.state().items).toHaveLength(1)
    expect(sends).toEqual([])
  })

  it('takes a file off the list and what the server has of it with it', async () => {
    const { sender, statuses, send, cancelled } = setup('a.jpg', 'b.jpg', 'c.jpg')
    sender.start('Lena')
    await settle()
    send(0).onLocation?.('/uploads/a')
    const [first] = sender.state().items
    sender.remove(first?.id ?? '')
    await settle()

    expect(send(0).signal.aborted).toBe(true)
    expect(cancelled).toEqual(['/uploads/a'])
    expect(statuses()).toEqual(['sending', 'sending'])
    expect(send(2).name).toBe('c.jpg')
  })
})

describe('trouble', () => {
  it.each([
    refusal(0, NETWORK_ERROR),
    refusal(502, 'unexpected'),
    refusal(429, 'too_many_attempts'),
    refusal(507, 'insufficient_storage'),
    refusal(507, 'originals_unavailable'),
  ])('rests and goes on by itself after $code', async (error) => {
    const { sender, statuses, sends, send } = setup('a.jpg')
    sender.start('Lena')
    await settle()
    send(0).onLocation?.('/uploads/a')
    send(0).fail(error)
    await vi.advanceTimersByTimeAsync(10)
    expect(statuses()).toEqual(['held'])

    await vi.advanceTimersByTimeAsync(REST_MS - 20)
    expect(sends).toHaveLength(1)
    await vi.advanceTimersByTimeAsync(20)
    expect(statuses()).toEqual(['sending'])
    // From where it broke off.
    expect(send(1).location).toBe('/uploads/a')
  })

  it('goes on at once when the connection is back', async () => {
    const { sender, statuses, send } = setup('a.jpg')
    sender.start('Lena')
    await settle()
    send(0).fail(refusal(0, NETWORK_ERROR))
    await vi.advanceTimersByTimeAsync(10)
    sender.resume()
    await settle()
    expect(statuses()).toEqual(['sending'])
    // The rest is over too, and does not start anything twice.
    await vi.advanceTimersByTimeAsync(REST_MS * 2)
    expect(statuses()).toEqual(['sending'])
  })

  it('rests as well when no batch can be opened', async () => {
    const { transport, sends } = fakeServer()
    const begin = vi.fn(transport.begin).mockRejectedValueOnce(refusal(429, 'too_many_attempts'))
    const sender = new GuestSender({ ...transport, begin })
    sender.choose([photo('a.jpg'), photo('b.jpg')], MB)
    sender.start('Lena')
    await vi.advanceTimersByTimeAsync(10)
    expect(sender.state().items.map((item) => item.status)).toEqual(['held', 'held'])
    await vi.advanceTimersByTimeAsync(REST_MS)
    expect(begin).toHaveBeenCalledTimes(2)
    expect(sends).toHaveLength(2)
  })

  it.each(['link_password_required', 'adding_not_allowed', 'link_not_found', 'link_full'])(
    'stops everything after %s, and can go on from there',
    async (code) => {
      const { sender, statuses, sends, send } = setup('a.jpg', 'b.jpg', 'c.jpg')
      sender.start('Lena')
      await settle()
      send(1).onLocation?.('/uploads/b')
      send(0).fail(refusal(403, code))
      await settle()

      expect(sender.state().halted?.code).toBe(code)
      expect(send(1).signal.aborted).toBe(true)
      expect(statuses()).toEqual(['waiting', 'waiting', 'waiting'])
      await vi.advanceTimersByTimeAsync(REST_MS * 2)
      expect(sends).toHaveLength(2)

      sender.resume()
      await settle()
      expect(sender.state().halted).toBeUndefined()
      expect(send(3)).toMatchObject({ name: 'b.jpg', location: '/uploads/b' })
    },
  )

  it('begins afresh once when the server has forgotten the batch', async () => {
    const { sender, statuses, names, send } = setup('a.jpg', 'b.jpg')
    sender.start('Lena')
    await settle()
    send(0).onLocation?.('/uploads/a')
    send(0).fail(refusal(404, 'guest_batch_not_found'))
    send(1).fail(refusal(404, 'guest_batch_not_found'))
    await settle()
    expect(names).toEqual(['Lena', 'Lena'])
    expect(send(2)).toMatchObject({ batch: 'batch-2', location: undefined })
    expect(send(3).batch).toBe('batch-2')

    send(2).fail(refusal(404, 'guest_batch_not_found'))
    await settle()
    expect(statuses()).toEqual(['failed', 'sending'])
  })

  it('says of a file the browser can no longer read that it is gone', async () => {
    const server = fakeServer()
    const sender = new GuestSender(server.transport)
    const file = photo('a.jpg')
    vi.spyOn(file, 'slice').mockReturnValue(
      Object.assign(new Blob(), { arrayBuffer: () => Promise.reject(new DOMException('gone', 'NotFoundError')) }),
    )
    sender.choose([file], MB)
    sender.start('Lena')
    await settle()
    server.sends[0]?.fail(refusal(0, NETWORK_ERROR))
    await settle()

    const [item] = sender.state().items
    expect(item).toMatchObject({ status: 'failed', error: { code: FILE_UNREADABLE } })
    expect(item && canRetry(item)).toBe(false)
  })

  it('leaves the others alone when one is refused, and tries it again when asked', async () => {
    const { sender, statuses, send } = setup('a.jpg', 'b.jpg')
    sender.start('Lena')
    await settle()
    send(0).fail(refusal(415, 'unsupported_media'))
    send(1).fail(refusal(400, 'invalid_request'))
    await settle()
    expect(statuses()).toEqual(['failed', 'failed'])
    expect(summarize(sender.state().items)).toMatchObject({ failed: 2, underWay: 0, progress: 0 })

    sender.retry()
    await settle()
    expect(statuses()).toEqual(['failed', 'sending'])
    expect(send(2).name).toBe('b.jpg')
  })
})
