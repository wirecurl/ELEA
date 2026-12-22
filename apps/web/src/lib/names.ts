import { m } from '@/paraglide/messages'

/** The server takes names of albums and of the shared library with 1 to 100 characters after trimming. */
export const NAME_MAX_LENGTH = 100

/** What is wrong with a name, if anything. */
export function nameError(name: string): string | undefined {
  const trimmed = name.trim()
  if (trimmed === '') return m.name_missing()
  if ([...trimmed].length > NAME_MAX_LENGTH) return m.name_too_long({ max: NAME_MAX_LENGTH.toString() })
  return undefined
}
