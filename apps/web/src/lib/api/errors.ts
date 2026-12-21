import { m } from '@/paraglide/messages'

import { ApiError, INVALID_RESPONSE, NETWORK_ERROR } from './client'

const messages = new Map<string, () => string>([
  [NETWORK_ERROR, m.error_network],
  [INVALID_RESPONSE, m.error_invalid_response],
  ['unauthenticated', m.error_unauthenticated],
  ['invalid_credentials', m.error_invalid_credentials],
  ['too_many_attempts', m.error_too_many_attempts],
  ['invitation_not_found', m.error_invitation_not_found],
  ['invitation_expired', m.error_invitation_expired],
  ['invitation_used', m.error_invitation_used],
  ['username_taken', m.error_username_taken],
])

/** The translated text for an error; the one place that maps API error codes to words. */
export function errorMessage(error: unknown): string {
  const message = error instanceof ApiError ? messages.get(error.code) : undefined
  return (message ?? m.error_unexpected)()
}
