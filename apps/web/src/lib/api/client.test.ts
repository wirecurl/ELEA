import { afterEach, describe, expect, expectTypeOf, it, vi } from 'vitest'

import { apiError, empty, json, mockApi } from '@/test/api'
import { me } from '@/test/app'

import { ApiError, INVALID_RESPONSE, NETWORK_ERROR, request } from './client'
import type { ImmichSource, Me, Settings } from './schema.gen'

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

const settings = { snapshotsEnabled: true, trashDays: 30 }

describe('request', () => {
  it('sends a same-origin JSON request and returns the answer', async () => {
    mockApi({ 'PATCH /api/admin/settings': () => json(200, settings) })
    const result = await request('patch', '/api/admin/settings', { body: { trashDays: 30 } })

    expect(result).toEqual(settings)
    const [, init] = vi.mocked(fetch).mock.calls[0] ?? []
    expect(init?.method).toBe('PATCH')
    expect(init?.credentials).toBe('same-origin')
    expect(init?.body).toBe('{"trashDays":30}')
    const headers = new Headers(init?.headers)
    expect(headers.get('Accept')).toBe('application/json')
    expect(headers.get('Content-Type')).toBe('application/json')
  })

  it('sends no body and no content type without a body', async () => {
    mockApi({ 'GET /api/devices': () => json(200, []) })
    await request('get', '/api/devices')

    const [, init] = vi.mocked(fetch).mock.calls[0] ?? []
    expect(init?.method).toBe('GET')
    expect(init?.body).toBeUndefined()
    expect(new Headers(init?.headers).has('Content-Type')).toBe(false)
  })

  it('fills in and escapes path parameters', async () => {
    const calls = mockApi({ 'DELETE /api/devices/a%2Fb%3Fc': () => empty() })
    await request('delete', '/api/devices/{id}', { params: { id: 'a/b?c' } })

    expect(calls.map((call) => call.path)).toEqual(['/api/devices/a%2Fb%3Fc'])
  })

  it('appends escaped query parameters', async () => {
    const calls = mockApi({ 'GET /api/timeline?scope=shared&month=2024-05': () => json(200, []) })
    await request('get', '/api/timeline', { query: { scope: 'shared', month: '2024-05' } })

    expect(calls.map((call) => call.path)).toEqual(['/api/timeline?scope=shared&month=2024-05'])
  })

  it('sends numbers and leaves out undefined query parameters', async () => {
    const calls = mockApi({
      'GET /api/trash?limit=50': () => json(200, { assets: [], hasMore: false }),
      'GET /api/timeline/buckets?scope=all': () => json(200, []),
    })
    await request('get', '/api/trash', { query: { offset: undefined, limit: 50 } })
    await request('get', '/api/timeline/buckets', { query: { scope: 'all', view: undefined } })

    expect(calls.map((call) => call.path)).toEqual(['/api/trash?limit=50', '/api/timeline/buckets?scope=all'])
  })

  it('answers 204 with undefined', async () => {
    mockApi({ 'DELETE /api/auth/session': () => empty() })
    await expect(request('delete', '/api/auth/session')).resolves.toBeUndefined()
  })

  it('turns the error body into an ApiError', async () => {
    mockApi({ 'GET /api/me': () => apiError(401, 'unauthenticated') })
    const error = await caught(request('get', '/api/me'))

    expect(error).toBeInstanceOf(ApiError)
    expect(error).toMatchObject({ status: 401, code: 'unauthenticated', message: 'test: unauthenticated' })
  })

  it('keeps the assets an error names, and only those that are ids', async () => {
    mockApi({
      'GET /api/me': () => json(409, { error: 'asset_trashed', message: 'in the trash', assetIds: ['a', 2, 'b'] }),
    })

    expect(await caught(request('get', '/api/me'))).toMatchObject({ code: 'asset_trashed', assetIds: ['a', 'b'] })
    mockApi({ 'GET /api/me': () => apiError(404, 'assets_not_found') })
    expect(await caught(request('get', '/api/me'))).toMatchObject({ assetIds: [] })
  })

  it('reports errors of answers without a body', async () => {
    mockApi({ 'POST /api/auth/session': () => apiError(429, 'too_many_attempts') })
    const body = { username: 'anna', password: 'x' }
    expect(await caught(request('post', '/api/auth/session', { body }))).toMatchObject({
      status: 429,
      code: 'too_many_attempts',
    })
  })

  it('reports an error answer without an error body as invalid', async () => {
    mockApi({ 'GET /api/me': () => new Response('<html>Bad Gateway</html>', { status: 502 }) })
    expect(await caught(request('get', '/api/me'))).toMatchObject({ status: 502, code: INVALID_RESPONSE })
  })

  it('reports an error body of the wrong shape as invalid', async () => {
    mockApi({ 'GET /api/me': () => json(400, { error: 42, message: 'x' }) })
    expect(await caught(request('get', '/api/me'))).toMatchObject({ status: 400, code: INVALID_RESPONSE })
  })

  it('reports a success answer that is not JSON as invalid', async () => {
    mockApi({ 'GET /api/me': () => new Response('<html>ok</html>', { status: 200 }) })
    expect(await caught(request('get', '/api/me'))).toMatchObject({ status: 200, code: INVALID_RESPONSE })
  })

  it('reports a failed connection as a network error', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')))
    expect(await caught(request('get', '/api/me'))).toMatchObject({ status: 0, code: NETWORK_ERROR })
  })

  it('passes a cancellation through unchanged', async () => {
    const abort = new DOMException('aborted', 'AbortError')
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(abort))
    const controller = new AbortController()
    controller.abort()

    expect(await caught(request('get', '/api/me', { signal: controller.signal }))).toBe(abort)
  })
})

describe('request types', () => {
  it('come from the OpenAPI document', async () => {
    mockApi({
      'GET /api/me': () => json(200, me),
      'PATCH /api/admin/settings': () => json(200, settings),
      'DELETE /api/devices/x': () => empty(),
      'POST /api/admin/immich-sources/x/run': () => json(202, {}),
    })

    expectTypeOf(await request('get', '/api/me')).toEqualTypeOf<Me>()
    expectTypeOf(await request('patch', '/api/admin/settings', { body: {} })).toEqualTypeOf<Settings>()
    expectTypeOf(await request('delete', '/api/devices/{id}', { params: { id: 'x' } })).toEqualTypeOf<undefined>()
    expectTypeOf(
      await request('post', '/api/admin/immich-sources/{id}/run', { params: { id: 'x' } }),
    ).toEqualTypeOf<ImmichSource>()
  })

  it('refuse what the OpenAPI document does not allow', () => {
    // Only the compiler checks these; sent, they would reach a server that refuses them.
    const refused = async () => {
      // @ts-expect-error -- the path has no such method
      await request('post', '/api/me')
      // @ts-expect-error -- the path parameter is missing
      await request('delete', '/api/devices/{id}')
      // @ts-expect-error -- a GET takes no body
      await request('get', '/api/me', { body: {} })
      // @ts-expect-error -- the body has the wrong type
      await request('patch', '/api/admin/settings', { body: { trashDays: '30' } })
      // @ts-expect-error -- the query parameters are missing
      await request('get', '/api/timeline/buckets')
      // @ts-expect-error -- the scope is not one the server knows
      await request('get', '/api/timeline/buckets', { query: { scope: 'everything' } })
      // @ts-expect-error -- the path takes no query parameters
      await request('get', '/api/me', { query: {} })
    }
    expectTypeOf(refused).returns.resolves.toBeVoid()
  })
})
