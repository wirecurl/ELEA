import { describe, expect, it, vi } from 'vitest'

import { ApiError, NETWORK_ERROR } from './client'
import { meQuery } from './endpoints'
import { createQueryClient } from './query-client'

const unauthenticated = new ApiError(401, 'unauthenticated', 'x')

function failingQuery(queryKey: string[], error: Error, attempts: { count: number }) {
  return {
    queryKey,
    queryFn: () => {
      attempts.count += 1
      throw error
    },
    retryDelay: 0,
  }
}

describe('createQueryClient', () => {
  it('ends the session when a signed-in request finds it gone', async () => {
    const onSessionEnded = vi.fn()
    const client = createQueryClient({ onSessionEnded })
    client.setQueryData(meQuery.queryKey, {
      id: 'u',
      username: 'anna',
      name: 'Anna',
      isAdmin: false,
      personalLibraryId: 'l',
    })
    client.setQueryData(['albums'], [])

    await expect(client.fetchQuery(failingQuery(['photos'], unauthenticated, { count: 0 }))).rejects.toBe(
      unauthenticated,
    )

    expect(onSessionEnded).toHaveBeenCalledOnce()
    expect(client.getQueryData(meQuery.queryKey)).toBeUndefined()
    expect(client.getQueryData(['albums'])).toBeUndefined()
  })

  it('leaves the guard alone when nobody is signed in', async () => {
    const onSessionEnded = vi.fn()
    const client = createQueryClient({ onSessionEnded })

    await expect(client.fetchQuery(failingQuery(['me'], unauthenticated, { count: 0 }))).rejects.toBe(unauthenticated)
    expect(onSessionEnded).not.toHaveBeenCalled()
  })

  it('ignores other errors', async () => {
    const onSessionEnded = vi.fn()
    const client = createQueryClient({ onSessionEnded })
    client.setQueryData(meQuery.queryKey, { id: 'u', username: 'a', name: 'A', isAdmin: false, personalLibraryId: 'l' })

    await expect(
      client.fetchQuery(failingQuery(['x'], new ApiError(401, 'invalid_credentials', 'x'), { count: 0 })),
    ).rejects.toThrow()
    expect(onSessionEnded).not.toHaveBeenCalled()
    expect(client.getQueryData(meQuery.queryKey)).toBeDefined()
  })

  it('retries only what may pass on another try', async () => {
    const client = createQueryClient({ onSessionEnded: () => {} })
    const retryable = [new ApiError(0, NETWORK_ERROR, 'x'), new ApiError(503, 'unavailable', 'x')]
    const final = [new ApiError(404, 'invitation_not_found', 'x'), unauthenticated, new Error('bug')]

    for (const error of retryable) {
      const attempts = { count: 0 }
      await client.fetchQuery(failingQuery([error.code], error, attempts)).catch(() => {})
      expect(attempts.count, error.code).toBe(3)
    }
    for (const error of final) {
      const attempts = { count: 0 }
      await client.fetchQuery(failingQuery([error.message], error, attempts)).catch(() => {})
      expect(attempts.count, error.message).toBe(1)
    }
  })
})
