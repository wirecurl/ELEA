import { thumbHashToDataURL } from 'thumbhash'

/** Decoded placeholders, most recently used last; enough for a few screens of tiles. */
const cache = new Map<string, string | undefined>()
const CACHE_SIZE = 2000

/** The placeholder image of a thumbhash in base64; `undefined` when it cannot be decoded. */
export function thumbhashUrl(hash: string): string | undefined {
  if (cache.has(hash)) {
    const url = cache.get(hash)
    cache.delete(hash)
    cache.set(hash, url)
    return url
  }
  const url = decode(hash)
  cache.set(hash, url)
  if (cache.size > CACHE_SIZE) {
    const oldest = cache.keys().next()
    if (!oldest.done) cache.delete(oldest.value)
  }
  return url
}

/** A thumbhash starts with a five-byte header; the decoder reads past the end of anything shorter. */
const MIN_BYTES = 5

function decode(hash: string): string | undefined {
  try {
    const bytes = Uint8Array.from(atob(hash), (char) => char.charCodeAt(0))
    return bytes.length < MIN_BYTES ? undefined : thumbHashToDataURL(bytes)
  } catch {
    return undefined
  }
}
