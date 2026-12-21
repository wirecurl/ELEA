/**
 * The path to return to after sign-in, taken from the URL. Only a target on this origin is kept, so
 * the parameter cannot send anyone to another site; the result is a path, never a full URL.
 */
export function safeRedirect(value: unknown): string | undefined {
  if (typeof value !== 'string' || value === '') return undefined
  let url: URL
  try {
    url = new URL(value, window.location.origin)
  } catch {
    return undefined
  }
  if (url.origin !== window.location.origin) return undefined
  return `${url.pathname}${url.search}${url.hash}`
}
