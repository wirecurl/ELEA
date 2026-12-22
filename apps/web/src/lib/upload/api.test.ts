import { afterEach, describe, expect, it, vi } from 'vitest'

import { INVALID_RESPONSE, NETWORK_ERROR } from '@/lib/api/client'
import { json, mockApi } from '@/test/api'

import { cancelUpload, factHeaders, isKnown, roleOf, sha256, uploadInParts, uploadPlain } from './api'
import { CHUNK_BYTES } from './resumable'

interface Answer {
  status: number
  headers?: Record<string, string>
  body?: unknown
  /** The connection drops instead of answering. */
  drop?: boolean
}

interface Sent {
  method: string
  url: string
  headers: Record<string, string>
  size: number | undefined
}

/** Stands in for XMLHttpRequest, answering each request with the next scripted answer. */
function fakeXhr(answers: Answer[]) {
  const sent: Sent[] = []
  class FakeXhr extends EventTarget {
    readonly upload = new EventTarget()
    status = 0
    responseText = ''
    #method = ''
    #url = ''
    #headers: Record<string, string> = {}
    #answer: Answer | undefined

    open(method: string, url: string) {
      this.#method = method
      this.#url = url
    }

    setRequestHeader(name: string, value: string) {
      this.#headers[name] = value
    }

    getResponseHeader(name: string) {
      return this.#answer?.headers?.[name] ?? null
    }

    send(body: Blob | null) {
      sent.push({ method: this.#method, url: this.#url, headers: this.#headers, size: body?.size })
      const answer = answers.shift()
      if (!answer) throw new Error(`unexpected request: ${this.#method} ${this.#url}`)
      this.#answer = answer
      setTimeout(() => {
        if (answer.drop) {
          this.dispatchEvent(new Event('error'))
          return
        }
        const progress = new Event('progress')
        Object.defineProperty(progress, 'loaded', { value: body?.size ?? 0 })
        this.upload.dispatchEvent(progress)
        this.status = answer.status
        this.responseText = answer.body === undefined ? '' : JSON.stringify(answer.body)
        this.dispatchEvent(new Event('load'))
      }, 0)
    }

    abort() {
      this.dispatchEvent(new Event('abort'))
    }
  }
  vi.stubGlobal('XMLHttpRequest', FakeXhr)
  return sent
}

afterEach(() => {
  vi.unstubAllGlobals()
})

const file = (name: string, type: string, size = 4, lastModified = Date.UTC(2024, 5, 10, 8, 15, 30)) =>
  new File([new Uint8Array(size)], name, { type, lastModified })

describe('facts', () => {
  it('takes the role from the media type, else from the extension', () => {
    expect(roleOf(file('a.mov', 'video/quicktime'))).toBe('video')
    expect(roleOf(file('a.heic', 'image/heic'))).toBe('photo')
    expect(roleOf(file('a.MKV', ''))).toBe('video')
    expect(roleOf(file('a.CR3', ''))).toBe('photo')
    expect(roleOf(file('noextension', ''))).toBe('photo')
  })

  it('sends the file name percent-encoded and the file time in RFC 3339', () => {
    expect(factHeaders(file('Ferien Süd+%.jpg', 'image/jpeg'))).toEqual({
      'Elea-Resource-Role': 'photo',
      'Elea-Filename': 'Ferien%20S%C3%BCd%2B%25.jpg',
      'Elea-Created': '2024-06-10T08:15:30.000Z',
    })
  })

  it('leaves out a file time the browser does not know', () => {
    const unknown = file('a.jpg', 'image/jpeg')
    // happy-dom turns a time of 0 into the current time; browsers keep it.
    Object.defineProperty(unknown, 'lastModified', { value: 0 })
    expect(factHeaders(unknown)).not.toHaveProperty('Elea-Created')
  })
})

describe('sha256', () => {
  it('hashes the bytes in lowercase hex', async () => {
    const abc = new File(['abc'], 'a.txt')
    expect(await sha256(abc)).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad')
  })

  it('has no hash without the digest of a secure context', async () => {
    vi.stubGlobal('crypto', {})
    expect(await sha256(new File(['abc'], 'a.txt'))).toBeUndefined()
  })
})

describe('isKnown', () => {
  it('asks by the hash and the role', async () => {
    const calls = mockApi({
      'POST /api/uploads/check': () => json(200, { items: [{ localId: 'web', role: 'video', found: 'sha256' }] }),
    })

    expect(await isKnown(file('a.mp4', 'video/mp4'), 'f'.repeat(64))).toBe(true)
    expect(calls[0]?.body).toEqual({ items: [{ localId: 'web', role: 'video', sha256: 'f'.repeat(64) }] })
  })

  it('answers no when the server does not hold the file', async () => {
    mockApi({ 'POST /api/uploads/check': () => json(200, { items: [{ localId: 'web', role: 'photo', found: null }] }) })
    expect(await isKnown(file('a.jpg', 'image/jpeg'), 'f'.repeat(64))).toBe(false)
  })
})

describe('uploadPlain', () => {
  it('posts the file with its facts and reports progress', async () => {
    const sent = fakeXhr([{ status: 201, body: { assetId: 'A', outcome: 'created' } }])
    const progress: number[] = []

    const answer = await uploadPlain(
      file('a.jpg', 'image/jpeg'),
      (bytes) => progress.push(bytes),
      new AbortController().signal,
    )

    expect(answer).toEqual({ assetId: 'A', outcome: 'created' })
    expect(sent).toEqual([
      {
        method: 'POST',
        url: '/api/uploads',
        headers: expect.objectContaining({ 'Elea-Resource-Role': 'photo', Accept: 'application/json' }),
        size: 4,
      },
    ])
    expect(progress).toEqual([4])
  })

  it('turns an error answer into its code, and a dropped connection into a network error', async () => {
    fakeXhr([
      { status: 415, body: { error: 'unsupported_media', message: 'no' } },
      { status: 0, drop: true },
      { status: 200, body: { assetId: 'A', outcome: 'renamed' } },
    ])
    const signal = new AbortController().signal

    await expect(uploadPlain(file('a.txt', 'text/plain'), () => {}, signal)).rejects.toMatchObject({
      status: 415,
      code: 'unsupported_media',
    })
    await expect(uploadPlain(file('a.jpg', 'image/jpeg'), () => {}, signal)).rejects.toMatchObject({
      code: NETWORK_ERROR,
    })
    await expect(uploadPlain(file('a.jpg', 'image/jpeg'), () => {}, signal)).rejects.toMatchObject({
      code: INVALID_RESPONSE,
    })
  })

  it('rejects with the reason when cancelled', async () => {
    fakeXhr([{ status: 201, body: { assetId: 'A', outcome: 'created' } }])
    const controller = new AbortController()
    const upload = uploadPlain(file('a.jpg', 'image/jpeg'), () => {}, controller.signal)
    controller.abort('cancelled')
    await expect(upload).rejects.toBe('cancelled')
  })
})

describe('uploadInParts', () => {
  it('speaks the resumable upload protocol and resumes from the offset after a dropped part', async () => {
    const size = CHUNK_BYTES + 10
    const sent = fakeXhr([
      { status: 201, headers: { Location: '/api/uploads/u1', 'Upload-Offset': '0' } },
      { status: 204, headers: { 'Upload-Offset': String(CHUNK_BYTES) } },
      { status: 0, drop: true },
      { status: 204, headers: { 'Upload-Offset': String(CHUNK_BYTES + 4) } },
      { status: 200, body: { assetId: 'A', outcome: 'extended' } },
    ])
    const located: string[] = []
    vi.useFakeTimers({ toFake: ['setTimeout'] })

    const upload = uploadInParts(file('big.mov', 'video/quicktime', size), {
      onLocation: (location) => located.push(location),
      onOffset: () => {},
      onProgress: () => {},
      onRetry: () => {},
      signal: new AbortController().signal,
    })
    await vi.runAllTimersAsync()
    vi.useRealTimers()

    expect(await upload).toEqual({ assetId: 'A', outcome: 'extended' })
    expect(located).toEqual(['/api/uploads/u1'])
    expect(sent.map(({ method, url, size: bytes }) => [method, url, bytes])).toEqual([
      ['POST', '/api/uploads', undefined],
      ['PATCH', '/api/uploads/u1', CHUNK_BYTES],
      ['PATCH', '/api/uploads/u1', 10],
      ['HEAD', '/api/uploads/u1', undefined],
      ['PATCH', '/api/uploads/u1', 6],
    ])
    expect(sent[0]?.headers).toMatchObject({
      'Upload-Complete': '?0',
      'Upload-Length': String(size),
      'Elea-Resource-Role': 'video',
    })
    expect(sent[1]?.headers).toMatchObject({
      'Upload-Offset': '0',
      'Upload-Complete': '?0',
      'Content-Type': 'application/partial-upload',
    })
    expect(sent[4]?.headers).toMatchObject({ 'Upload-Offset': String(CHUNK_BYTES + 4), 'Upload-Complete': '?1' })
  })

  it('fails when the server gives no upload address or offset', async () => {
    fakeXhr([{ status: 201, headers: {} }])
    const callbacks = { onLocation: () => {}, onOffset: () => {}, onProgress: () => {}, onRetry: () => {} }
    await expect(
      uploadInParts(file('big.mov', 'video/quicktime'), { ...callbacks, signal: new AbortController().signal }),
    ).rejects.toMatchObject({ code: INVALID_RESPONSE })

    fakeXhr([{ status: 204, headers: { 'Upload-Offset': 'many' } }])
    await expect(
      uploadInParts(file('big.mov', 'video/quicktime'), {
        ...callbacks,
        location: '/api/uploads/u1',
        signal: new AbortController().signal,
      }),
    ).rejects.toMatchObject({ code: INVALID_RESPONSE })
  })
})

describe('cancelUpload', () => {
  it('deletes the upload', async () => {
    const sent = fakeXhr([{ status: 204 }])
    await cancelUpload('/api/uploads/u1')
    expect(sent.map(({ method, url }) => [method, url])).toEqual([['DELETE', '/api/uploads/u1']])
  })
})
