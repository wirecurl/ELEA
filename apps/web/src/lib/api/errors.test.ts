import { describe, expect, it } from 'vitest'

import { m } from '@/paraglide/messages'

import { ApiError, NETWORK_ERROR } from './client'
import { errorMessage } from './errors'

describe('errorMessage', () => {
  it('translates a known code', () => {
    expect(errorMessage(new ApiError(409, 'username_taken', 'x'))).toBe(m.error_username_taken())
    expect(errorMessage(new ApiError(0, NETWORK_ERROR, 'x'))).toBe(m.error_network())
  })

  it('falls back for an unknown code and for other errors', () => {
    expect(errorMessage(new ApiError(400, 'something_new', 'x'))).toBe(m.error_unexpected())
    expect(errorMessage(new Error('boom'))).toBe(m.error_unexpected())
    expect(errorMessage(undefined)).toBe(m.error_unexpected())
  })
})
