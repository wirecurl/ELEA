/** An error code the server put into a URL it sent the browser back to; anything else is dropped. */
export function errorCode(value: unknown): string | undefined {
  return typeof value === 'string' && /^[a-z_]{1,64}$/.test(value) ? value : undefined
}
