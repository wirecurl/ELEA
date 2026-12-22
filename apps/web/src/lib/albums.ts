import { m } from '@/paraglide/messages'

/** The server takes 1 to 100 characters after trimming. */
export const ALBUM_NAME_MAX_LENGTH = 100

/** What is wrong with an album name, if anything. */
export function albumNameError(name: string): string | undefined {
  const trimmed = name.trim()
  if (trimmed === '') return m.album_name_missing()
  if ([...trimmed].length > ALBUM_NAME_MAX_LENGTH)
    return m.album_name_too_long({ max: ALBUM_NAME_MAX_LENGTH.toString() })
  return undefined
}
