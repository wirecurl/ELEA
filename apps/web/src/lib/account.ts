import type { AcceptInvitationRequest } from '@/lib/api/types'
import { m } from '@/paraglide/messages'

/** The server's limits for a new account; checked here as well so mistakes show before sending. */
export const USERNAME_MAX_LENGTH = 64
export const NAME_MAX_LENGTH = 100
export const PASSWORD_MIN_BYTES = 10
export const PASSWORD_MAX_BYTES = 1024

const USERNAME_PATTERN = /^[a-z0-9._-]+$/

export interface AccountInput {
  username: string
  name: string
  password: string
  confirmation: string
}

export type AccountErrors = Partial<Record<keyof AccountInput, string>>

export type AccountValidation =
  { request: AcceptInvitationRequest; errors?: never } | { errors: AccountErrors; request?: never }

/** Usernames are stored lowercased; surrounding spaces are never part of one. */
export const normalizeUsername = (username: string) => username.trim().toLowerCase()

export function validateAccount(input: AccountInput): AccountValidation {
  const username = normalizeUsername(input.username)
  const name = input.name.trim()
  const { password, confirmation } = input
  const passwordBytes = new TextEncoder().encode(password).length
  const errors: AccountErrors = {}

  if (username === '') errors.username = m.account_username_missing()
  else if (username.length > USERNAME_MAX_LENGTH)
    errors.username = m.account_too_long({ max: USERNAME_MAX_LENGTH.toString() })
  else if (!USERNAME_PATTERN.test(username)) errors.username = m.account_username_invalid()

  if (name === '') errors.name = m.account_name_missing()
  else if ([...name].length > NAME_MAX_LENGTH) errors.name = m.account_too_long({ max: NAME_MAX_LENGTH.toString() })

  if (passwordBytes < PASSWORD_MIN_BYTES)
    errors.password = m.account_password_too_short({ min: PASSWORD_MIN_BYTES.toString() })
  else if (passwordBytes > PASSWORD_MAX_BYTES) errors.password = m.account_password_too_long()

  if (confirmation !== password) errors.confirmation = m.account_password_mismatch()

  return Object.keys(errors).length > 0 ? { errors } : { request: { username, name, password } }
}
