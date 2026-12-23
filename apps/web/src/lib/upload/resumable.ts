import { ApiError, INSUFFICIENT_STORAGE, NETWORK_ERROR } from '@/lib/api/client'

/** Bytes per append: few requests, and small enough for the body limits of common reverse proxies. */
export const CHUNK_BYTES = 16 * 1024 * 1024
/** Waits before asking the server again after a failure; about two minutes in all. */
export const RETRY_DELAYS_MS = [1_000, 2_000, 4_000, 8_000, 15_000, 30_000, 30_000, 30_000]

/** The server side of a resumable upload (see `docs/uploads.md`), which answers the last part with a `T`. */
export interface ResumableServer<T> {
  /** Creates the upload and answers with its address. */
  create: (signal: AbortSignal) => Promise<string>
  /** Appends `part` at `offset`: the new offset, or the server's answer after the last part. */
  append: (
    location: string,
    offset: number,
    part: Blob,
    last: boolean,
    onProgress: (sent: number) => void,
    signal: AbortSignal,
  ) => Promise<{ offset: number } | { uploaded: T }>
  /** How many bytes the server holds. */
  offset: (location: string, signal: AbortSignal) => Promise<number>
}

export interface ResumableOptions {
  /** An upload created before, to continue. */
  location?: string
  onLocation: (location: string) => void
  /** Bytes the server confirmed it holds. */
  onOffset: (offset: number) => void
  /** Bytes the server holds or is receiving. */
  onProgress: (sent: number) => void
  /** A request failed and is tried again after a pause. */
  onRetry: () => void
  signal: AbortSignal
  sleep?: (ms: number, signal: AbortSignal) => Promise<void>
}

/**
 * Failures after which the server still has what arrived, so asking again may cure them: no answer, a server error, or
 * another request of ours in the way.
 */
export function recoverable(error: unknown): boolean {
  if (!(error instanceof ApiError)) return false
  return (
    error.code === NETWORK_ERROR ||
    error.status >= 500 ||
    error.code === 'upload_offset_mismatch' ||
    error.code === 'upload_superseded'
  )
}

export function sleep(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal.aborted) {
      reject(signal.reason)
      return
    }
    const onAbort = () => {
      clearTimeout(timer)
      reject(signal.reason)
    }
    const timer = setTimeout(() => {
      signal.removeEventListener('abort', onAbort)
      resolve()
    }, ms)
    signal.addEventListener('abort', onAbort, { once: true })
  })
}

/**
 * Uploads `file` in parts. After a failure it asks the server for its offset and goes on from there, so a dropped
 * connection costs at most the part in flight; it gives up after the last of the retry delays.
 */
export async function uploadResumable<T>(
  file: Blob,
  server: ResumableServer<T>,
  options: ResumableOptions,
): Promise<T> {
  const { signal, onProgress } = options
  const wait = options.sleep ?? sleep
  const location = options.location ?? (await server.create(signal))
  if (!options.location) options.onLocation(location)
  let offset: number | undefined = options.location ? undefined : 0
  let failures = 0
  for (;;) {
    try {
      if (offset === undefined) {
        offset = await server.offset(location, signal)
        options.onOffset(offset)
      }
      onProgress(offset)
      const start = offset
      const end = Math.min(start + CHUNK_BYTES, file.size)
      const result = await server.append(
        location,
        start,
        file.slice(start, end),
        end === file.size,
        (sent) => onProgress(start + sent),
        signal,
      )
      if ('uploaded' in result) return result.uploaded
      offset = result.offset
      options.onOffset(offset)
      failures = 0
    } catch (error) {
      // Space takes longer to come back than these retries last.
      const full = error instanceof ApiError && error.code === INSUFFICIENT_STORAGE
      const delay = full ? undefined : RETRY_DELAYS_MS[failures]
      if (signal.aborted || !recoverable(error) || delay === undefined) throw error
      failures += 1
      offset = undefined
      options.onRetry()
      await wait(delay, signal)
    }
  }
}
