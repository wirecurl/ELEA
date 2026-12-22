import { thumbHashToAverageRGBA, thumbHashToDataURL } from 'thumbhash'

/** Decoded placeholders, most recently used last; enough for a few screens of tiles. */
const cache = new Map<string, string | undefined>()
const CACHE_SIZE = 3000

function remember(hash: string, url: string | undefined) {
  cache.set(hash, url)
  if (cache.size <= CACHE_SIZE) return
  const [oldest, oldestUrl] = cache.entries().next().value ?? []
  if (oldest === undefined) return
  cache.delete(oldest)
  if (oldestUrl?.startsWith('blob:')) URL.revokeObjectURL(oldestUrl)
}

/** The placeholder image of a thumbhash in base64; `undefined` when it cannot be decoded. */
export function thumbhashUrl(hash: string): string | undefined {
  if (cache.has(hash)) return cachedThumbhashUrl(hash)
  const url = decodeThumbhash(hash)
  remember(hash, url)
  return url
}

/** The placeholder of a thumbhash if it is decoded already, without decoding it here. */
export function cachedThumbhashUrl(hash: string): string | undefined {
  const url = cache.get(hash)
  if (url !== undefined) {
    cache.delete(hash)
    cache.set(hash, url)
  }
  return url
}

let worker: Worker | undefined
let nextRequest = 0
const requests = new Map<number, { hashes: readonly string[]; done: () => void }>()

/**
 * Decodes the placeholders of `hashes` in a worker, so a month of them does not hold up scrolling. They come as blob
 * URLs: Chrome decodes a `data:` URL in a style synchronously, which costs a millisecond for each tile.
 */
export function decodeThumbhashes(hashes: readonly string[]): Promise<void> {
  const missing = [...new Set(hashes)].filter((hash) => !cache.has(hash))
  if (missing.length === 0) return Promise.resolve()
  if (!worker) {
    worker = new Worker(new URL('./thumbhash.worker.ts', import.meta.url), { type: 'module' })
    worker.addEventListener('message', (event: MessageEvent<{ id: number; urls: (string | undefined)[] }>) => {
      const request = requests.get(event.data.id)
      if (!request) return
      requests.delete(event.data.id)
      request.hashes.forEach((hash, index) => remember(hash, event.data.urls[index]))
      request.done()
    })
  }
  const id = nextRequest++
  const sent = worker
  return new Promise((resolve) => {
    requests.set(id, { hashes: missing, done: resolve })
    sent.postMessage({ id, hashes: missing })
  })
}

/** The average colour of a thumbhash as CSS, cheap enough to give every tile in its first frame. */
export function thumbhashColour(hash: string): string | undefined {
  const bytes = bytesOf(hash)
  if (!bytes) return undefined
  const { r, g, b } = thumbHashToAverageRGBA(bytes)
  return `rgb(${Math.round(r * 255)} ${Math.round(g * 255)} ${Math.round(b * 255)})`
}

/** A thumbhash starts with a five-byte header; the decoder reads past the end of anything shorter. */
const MIN_BYTES = 5

function bytesOf(hash: string): Uint8Array | undefined {
  try {
    const bytes = Uint8Array.from(atob(hash), (char) => char.charCodeAt(0))
    return bytes.length < MIN_BYTES ? undefined : bytes
  } catch {
    return undefined
  }
}

export function decodeThumbhash(hash: string): string | undefined {
  const bytes = bytesOf(hash)
  return bytes && thumbHashToDataURL(bytes)
}

/** The placeholder image of a thumbhash as a blob URL, which stays valid until it is revoked. */
export function thumbhashBlobUrl(hash: string): string | undefined {
  const url = decodeThumbhash(hash)
  if (!url) return undefined
  const png = Uint8Array.from(atob(url.slice(url.indexOf(',') + 1)), (char) => char.charCodeAt(0))
  return URL.createObjectURL(new Blob([png], { type: 'image/png' }))
}
