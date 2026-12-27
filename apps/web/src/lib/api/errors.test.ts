import { describe, expect, it } from 'vitest'

import openapi from '../../../../../crates/protocol/openapi.json'
import { m } from '@/paraglide/messages'

import { ApiError, NETWORK_ERROR } from './client'
import { errorMessage } from './errors'

/** Operations the web app never calls: apps sign in their installs there and open the hidden photos with a key. */
const NOT_CALLED = new Set(['/api/auth/device', '/api/auth/device/code', '/api/auth/app-sign-ins', '/api/hidden/key'])

/** The error codes the document names for each failure answer, such as "`invalid_request` or `forbidden`". */
function documentedCodes(): Set<string> {
  const codes = new Set<string>()
  for (const [path, item] of Object.entries(openapi.paths)) {
    if (NOT_CALLED.has(path)) continue
    for (const operation of Object.values(item)) {
      for (const [status, response] of Object.entries(operation.responses)) {
        if (Number(status) < 400 || typeof response !== 'object' || response === null) continue
        if (!('description' in response) || typeof response.description !== 'string') continue
        for (const [, code] of response.description.matchAll(/`([a-z_]+)`/g)) if (code) codes.add(code)
      }
    }
  }
  return codes
}

describe('errorMessage', () => {
  it('translates a known code', () => {
    expect(errorMessage(new ApiError(409, 'username_taken', 'x'))).toBe(m.error_username_taken())
    expect(errorMessage(new ApiError(0, NETWORK_ERROR, 'x'))).toBe(m.error_network())
  })

  it('translates every code the server documents for the calls the app makes', () => {
    const codes = [...documentedCodes()]
    expect(codes).toContain('last_admin')
    const untranslated = codes.filter((code) => errorMessage(new ApiError(400, code, 'x')) === m.error_unexpected())
    expect(untranslated).toEqual([])
  })

  it('translates a server failure', () => {
    expect(errorMessage(new ApiError(500, 'internal', 'x'))).toBe(m.error_internal())
  })

  it('falls back for an unknown code and for other errors', () => {
    expect(errorMessage(new ApiError(400, 'something_new', 'x'))).toBe(m.error_unexpected())
    expect(errorMessage(new Error('boom'))).toBe(m.error_unexpected())
    expect(errorMessage(undefined)).toBe(m.error_unexpected())
  })
})
