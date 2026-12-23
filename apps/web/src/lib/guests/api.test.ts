import { afterEach, describe, expect, it, vi } from 'vitest'

import { INVALID_RESPONSE } from '@/lib/api/client'
import { json, mockApi } from '@/test/api'
import { fakeXhr } from '@/test/xhr'

import { guestTransport } from './api'

afterEach(() => {
  vi.unstubAllGlobals()
})

const callbacks = {
  onLocation: () => undefined,
  onOffset: () => undefined,
  onProgress: () => undefined,
  onRetry: () => undefined,
  signal: new AbortController().signal,
}
const photo = new File(['abcd'], 'Süd.jpg', { type: 'image/jpeg', lastModified: Date.UTC(2026, 5, 20, 12) })

describe('guestTransport', () => {
  it('opens a batch under the name of the guest', async () => {
    const calls = mockApi({ 'POST /api/public/links/a%2Fb/batches': () => json(201, { id: 'batch' }) })
    expect(await guestTransport('a/b').begin('Lena')).toBe('batch')
    expect(calls[0]?.body).toEqual({ name: 'Lena' })
  })

  it('sends a file in parts, with its name and time and nothing else about it', async () => {
    const sent = fakeXhr([
      { status: 201, headers: { Location: '/api/public/links/a%2Fb/batches/c%20d/files/u1', 'Upload-Offset': '0' } },
      { status: 200, body: { bytes: 4 } },
    ])
    await guestTransport('a/b').send('c d', photo, callbacks)
    expect(sent.map(({ method, url }) => [method, url])).toEqual([
      ['POST', '/api/public/links/a%2Fb/batches/c%20d/files'],
      ['PATCH', '/api/public/links/a%2Fb/batches/c%20d/files/u1'],
    ])
    expect(Object.keys(sent[0]?.headers ?? {}).filter((name) => name.startsWith('Elea-'))).toEqual([
      'Elea-Filename',
      'Elea-Created',
    ])
  })

  it('does not take any other answer for a file that arrived', async () => {
    fakeXhr([
      { status: 204, headers: { 'Upload-Offset': '0' } },
      { status: 200, body: { ok: true } },
    ])
    await expect(
      guestTransport('token').send('batch', photo, {
        ...callbacks,
        location: '/api/public/links/a%2Fb/batches/c%20d/files/u1',
      }),
    ).rejects.toMatchObject({ code: INVALID_RESPONSE })
  })
})
