import { afterEach, describe, expect, it, vi } from 'vitest'

import { INVALID_RESPONSE } from '@/lib/api/client'
import { json, mockApi } from '@/test/api'

import { importFiles, importTransport } from './api'

interface Sent {
  method: string
  url: string
  headers: Record<string, string>
}

/** Answers every upload with `status`, `headers` and `body`. */
function stubXhr(answers: { status: number; headers?: Record<string, string>; body?: unknown }[]) {
  const sent: Sent[] = []
  class FakeXhr extends EventTarget {
    readonly upload = new EventTarget()
    status = 0
    responseText = ''
    #request: Sent = { method: '', url: '', headers: {} }
    #headers: Record<string, string> = {}
    open(method: string, url: string) {
      this.#request = { method, url, headers: {} }
    }
    setRequestHeader(name: string, value: string) {
      this.#request.headers[name] = value
    }
    getResponseHeader(name: string) {
      return this.#headers[name] ?? null
    }
    send() {
      sent.push(this.#request)
      const answer = answers.shift()
      if (!answer) throw new Error(`unexpected request: ${this.#request.method} ${this.#request.url}`)
      setTimeout(() => {
        this.status = answer.status
        this.#headers = answer.headers ?? {}
        this.responseText = answer.body === undefined ? '' : JSON.stringify(answer.body)
        this.dispatchEvent(new Event('load'))
      }, 0)
    }
  }
  vi.stubGlobal('XMLHttpRequest', FakeXhr)
  return sent
}

afterEach(() => void vi.unstubAllGlobals())

const { signal } = new AbortController()
const file = new File(['abcd'], 'ä.jpg', { lastModified: Date.UTC(2019, 6, 1) })
const found = { file, path: 'Köln/ä.jpg' }
const stored = { id: 'f1', name: found.path, bytes: 4, receivedBytes: 4 }

describe('importTransport', () => {
  it('sends a small file whole, with its path and when it was changed', async () => {
    const sent = stubXhr([{ status: 201, body: stored }])
    expect(await importTransport.addWhole('i1', found, () => {}, signal)).toEqual(stored)
    expect(sent).toEqual([
      {
        method: 'POST',
        url: '/api/imports/i1/files',
        headers: expect.objectContaining({
          'Elea-Filename': 'K%C3%B6ln%2F%C3%A4.jpg',
          'Elea-Created': '2019-07-01T00:00:00.000Z',
          'Upload-Complete': '?1',
        }),
      },
    ])
  })

  it('creates a file to append to in the import', async () => {
    const location = '/api/imports/i1/files/f1'
    const sent = stubXhr([
      { status: 201, headers: { Location: location, 'Upload-Offset': '0' } },
      { status: 201, body: stored },
    ])
    const callbacks = { onLocation: vi.fn(), onOffset: () => {}, onProgress: () => {}, onRetry: () => {}, signal }
    expect(await importTransport.addInParts('i1', found, callbacks)).toEqual(stored)
    expect(sent.map(({ method, url }) => `${method} ${url}`)).toEqual([
      'POST /api/imports/i1/files',
      `PATCH ${location}`,
    ])
    expect(callbacks.onLocation).toHaveBeenCalledWith(location)
    expect(importTransport.locationOf('i1', 'f1')).toBe(location)
  })

  it('does not take any answer for a stored file', async () => {
    stubXhr([{ status: 201, body: { id: 'f1' } }])
    await expect(importTransport.addWhole('i1', found, () => {}, signal)).rejects.toMatchObject({
      code: INVALID_RESPONSE,
    })
  })
})

describe('importFiles', () => {
  it('reads all pages', async () => {
    const other = { ...stored, id: 'f2', name: 'b.jpg' }
    mockApi({
      'GET /api/imports/i1/files?offset=0&limit=200': () => json(200, { files: [stored], hasMore: true }),
      'GET /api/imports/i1/files?offset=1&limit=200': () => json(200, { files: [other], hasMore: false }),
    })
    expect(await importFiles('i1')).toEqual([stored, other])
  })
})
