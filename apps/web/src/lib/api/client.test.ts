import { afterEach, describe, expect, it, vi } from 'vitest'

import { apiError, empty, json, mockApi } from '@/test/api'

import { ApiError, DecodeError, INVALID_RESPONSE, NETWORK_ERROR, requestEmpty, requestJson } from './client'

const identity = (value: unknown) => value

afterEach(() => {
  vi.unstubAllGlobals()
})

async function caught(promise: Promise<unknown>): Promise<unknown> {
  try {
    await promise
  } catch (error) {
    return error
  }
  throw new Error('expected the promise to reject')
}

describe('requestJson', () => {
  it('sends a same-origin JSON request and decodes the answer', async () => {
    mockApi({ 'POST /api/things': () => json(201, { id: 1 }) })
    const result = await requestJson('/api/things', identity, { method: 'POST', body: { name: 'x' } })

    expect(result).toEqual({ id: 1 })
    const [, init] = vi.mocked(fetch).mock.calls[0] ?? []
    expect(init?.credentials).toBe('same-origin')
    expect(init?.body).toBe('{"name":"x"}')
    const headers = new Headers(init?.headers)
    expect(headers.get('Accept')).toBe('application/json')
    expect(headers.get('Content-Type')).toBe('application/json')
  })

  it('sends no body and no content type without a body', async () => {
    mockApi({ 'GET /api/things': () => json(200, []) })
    await requestJson('/api/things', identity)

    const [, init] = vi.mocked(fetch).mock.calls[0] ?? []
    expect(init?.body).toBeUndefined()
    expect(new Headers(init?.headers).has('Content-Type')).toBe(false)
  })

  it('turns the error body into an ApiError', async () => {
    mockApi({ 'GET /api/me': () => apiError(401, 'unauthenticated') })
    const error = await caught(requestJson('/api/me', identity))

    expect(error).toBeInstanceOf(ApiError)
    expect(error).toMatchObject({ status: 401, code: 'unauthenticated', message: 'test: unauthenticated' })
  })

  it('reports an error answer without an error body as invalid', async () => {
    mockApi({ 'GET /api/me': () => new Response('<html>Bad Gateway</html>', { status: 502 }) })
    expect(await caught(requestJson('/api/me', identity))).toMatchObject({ status: 502, code: INVALID_RESPONSE })
  })

  it('reports an error body of the wrong shape as invalid', async () => {
    mockApi({ 'GET /api/me': () => json(400, { error: 42, message: 'x' }) })
    expect(await caught(requestJson('/api/me', identity))).toMatchObject({ status: 400, code: INVALID_RESPONSE })
  })

  it('reports a success answer that is not JSON as invalid', async () => {
    mockApi({ 'GET /api/me': () => new Response('ok', { status: 200 }) })
    expect(await caught(requestJson('/api/me', identity))).toMatchObject({ status: 200, code: INVALID_RESPONSE })
  })

  it('reports an answer the decoder rejects as invalid', async () => {
    mockApi({ 'GET /api/me': () => json(200, {}) })
    const decode = () => {
      throw new DecodeError('id: expected a string')
    }
    expect(await caught(requestJson('/api/me', decode))).toMatchObject({ code: INVALID_RESPONSE })
  })

  it('reports a failed connection as a network error', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')))
    expect(await caught(requestJson('/api/me', identity))).toMatchObject({ status: 0, code: NETWORK_ERROR })
  })

  it('passes a cancellation through unchanged', async () => {
    const abort = new DOMException('aborted', 'AbortError')
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(abort))
    const controller = new AbortController()
    controller.abort()

    expect(await caught(requestJson('/api/me', identity, { signal: controller.signal }))).toBe(abort)
  })
})

describe('requestEmpty', () => {
  it('accepts an answer without a body', async () => {
    mockApi({ 'DELETE /api/auth/session': () => empty() })
    await expect(requestEmpty('/api/auth/session', { method: 'DELETE' })).resolves.toBeUndefined()
  })

  it('still reports errors', async () => {
    mockApi({ 'POST /api/auth/session': () => apiError(429, 'too_many_attempts') })
    expect(await caught(requestEmpty('/api/auth/session', { method: 'POST', body: {} }))).toMatchObject({
      status: 429,
      code: 'too_many_attempts',
    })
  })
})
