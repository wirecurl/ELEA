import type { InvitationAccept, PasswordChange } from '@/lib/api/schema.gen'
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
  { request: InvitationAccept; errors?: never } | { errors: AccountErrors; request?: never }

/** Usernames are stored lowercased; surrounding spaces are never part of one. */
export const normalizeUsername = (username: string) => username.trim().toLowerCase()

export function validateAccount(input: AccountInput): AccountValidation {
  const { username, name, errors } = validateNames(input)
  const { password, confirmation } = input
  errors.password = passwordError(password)
  if (confirmation !== password) errors.confirmation = m.account_password_mismatch()

  return hasErrors(errors) ? { errors } : { request: { username, name, password } }
}

/** The username and display name of a new account, normalized, with what is wrong with them. */
export function validateNames(input: Pick<AccountInput, 'username' | 'name'>): {
  username: string
  name: string
  errors: AccountErrors
} {
  const username = normalizeUsername(input.username)
  const name = input.name.trim()
  const errors: AccountErrors = {}

  if (username === '') errors.username = m.account_username_missing()
  else if (username.length > USERNAME_MAX_LENGTH)
    errors.username = m.account_too_long({ max: USERNAME_MAX_LENGTH.toString() })
  else if (!USERNAME_PATTERN.test(username)) errors.username = m.account_username_invalid()

  if (name === '') errors.name = m.account_name_missing()
  else if ([...name].length > NAME_MAX_LENGTH) errors.name = m.account_too_long({ max: NAME_MAX_LENGTH.toString() })

  return { username, name, errors }
}

export interface PasswordChangeInput {
  current: string
  password: string
  confirmation: string
}

export type PasswordChangeErrors = Partial<Record<keyof PasswordChangeInput, string>>

export type PasswordChangeValidation =
  { request: PasswordChange; errors?: never } | { errors: PasswordChangeErrors; request?: never }

/** `hasPassword` is false for an account that sets its first password, which has no current one to give. */
export function validatePasswordChange(
  { current, password, confirmation }: PasswordChangeInput,
  hasPassword = true,
): PasswordChangeValidation {
  const errors: PasswordChangeErrors = {
    current: hasPassword && current === '' ? m.password_current_missing() : undefined,
    password: passwordError(password),
    confirmation: confirmation === password ? undefined : m.account_password_mismatch(),
  }
  if (hasErrors(errors)) return { errors }
  return { request: hasPassword ? { currentPassword: current, newPassword: password } : { newPassword: password } }
}

/** The server counts a password's length in bytes. */
export function passwordError(password: string): string | undefined {
  const bytes = new TextEncoder().encode(password).length
  if (bytes < PASSWORD_MIN_BYTES) return m.account_password_too_short({ min: PASSWORD_MIN_BYTES.toString() })
  if (bytes > PASSWORD_MAX_BYTES) return m.account_password_too_long()
  return undefined
}

const hasErrors = (errors: Record<string, string | undefined>) => Object.values(errors).some((e) => e !== undefined)
