import { afterEach, describe, expect, it, vi } from 'vitest'

import { json, mockApi, takeUnanswered } from './api'

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('mockApi', () => {
  it('answers from the handler of the method and path', async () => {
    const calls = mockApi({ 'POST /api/albums': () => json(201, { id: 'a' }) })

    const response = await fetch('/api/albums', { method: 'POST', body: '{"name":"Summer"}' })

    expect(await response.json()).toEqual({ id: 'a' })
    expect(calls).toEqual([{ method: 'POST', path: '/api/albums', body: { name: 'Summer' } }])
    expect(takeUnanswered()).toEqual([])
  })

  it('rejects and records every request without a handler, for the test to fail on', async () => {
    mockApi({ 'GET /api/me': () => json(200, {}) })

    await expect(fetch('/api/libraries')).rejects.toThrow('unexpected request: GET /api/libraries')
    await expect(fetch('/api/me', { method: 'DELETE' })).rejects.toThrow('unexpected request: DELETE /api/me')

    expect(takeUnanswered()).toEqual(['GET /api/libraries', 'DELETE /api/me'])
    expect(takeUnanswered()).toEqual([])
  })
})
