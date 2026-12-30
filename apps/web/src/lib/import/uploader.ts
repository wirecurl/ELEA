import { ApiError, isApiError, ORIGINALS_UNAVAILABLE, takesNothing } from '@/lib/api/client'
import type { ImportFile } from '@/lib/api/schema.gen'
import type { ResumableCallbacks } from '@/lib/upload/api'
import type { FoundFile } from '@/lib/upload/dropped'
import { DEFAULT_CONCURRENCY, HOLD_MS } from '@/lib/upload/queue'
import { CHUNK_BYTES, recoverable, RETRY_DELAYS_MS, sleep } from '@/lib/upload/resumable'

/** What the uploader needs from the server; the browser's is in `./api`, tests pass their own. */
export interface ImportTransport {
  /** Every file the import has, whole or not. */
  files: (importId: string, signal: AbortSignal) => Promise<ImportFile[]>
  addWhole: (
    importId: string,
    found: FoundFile,
    onProgress: (sent: number) => void,
    signal: AbortSignal,
  ) => Promise<ImportFile>
  addInParts: (importId: string, found: FoundFile, callbacks: ResumableCallbacks) => Promise<ImportFile>
  /** The address to go on with a file the import has a part of. */
  locationOf: (importId: string, fileId: string) => string
  remove: (importId: string, fileId: string, signal: AbortSignal) => Promise<unknown>
  /** Has the server look through the files, once all are there. */
  scan: (importId: string) => Promise<unknown>
}

export interface FailedFile {
  readonly path: string
  readonly error: unknown
}

/** The upload of an import's files from this page. */
export interface ImportUpload {
  readonly importId: string
  readonly active: boolean
  readonly files: number
  readonly filesDone: number
  readonly bytes: number
  /** Bytes the server holds or is receiving. */
  readonly bytesSent: number
  /** A file on its way. */
  readonly current?: string
  readonly trouble?: Trouble
  readonly failed: readonly FailedFile[]
  /** Why the upload ended early as a whole. */
  readonly error?: unknown
}

/** The connection was lost and is tried again, or the server takes nothing for now, for lack of space or of the originals. */
type Trouble = 'connection' | 'space' | 'originals'

/** Errors that hold for the import, so the other files need not be tried. */
const ENDS_ALL = new Set(['import_not_found', 'import_busy', 'import_too_many_files', 'unauthenticated'])

interface Run {
  importId: string
  controller: AbortController
  queue: FoundFile[]
  /** What the import has, by path. */
  known: Map<string, ImportFile>
  /** Bytes sent of the files on their way. */
  sending: Map<string, number>
  failed: { found: FoundFile; error: unknown }[]
  files: number
  filesDone: number
  bytes: number
  bytesDone: number
  trouble?: Trouble
}

const sizeOf = (found: readonly FoundFile[]) => found.reduce((sum, { file }) => sum + file.size, 0)

/**
 * Uploads the files of an import, several at a time. It lives outside React, so it goes on while the user moves around
 * the app. What the import has already is not sent again, so picking the same files after a break goes on where it
 * stopped. Once everything is there, the server is asked to look through it.
 */
export class ImportUploader {
  #run: Run | undefined
  #upload: ImportUpload | undefined
  readonly #listeners = new Set<() => void>()
  readonly #transport: ImportTransport
  readonly #sleep: typeof sleep

  constructor(transport: ImportTransport, wait: typeof sleep = sleep) {
    this.#transport = transport
    this.#sleep = wait
  }

  readonly current = (): ImportUpload | undefined => this.#upload

  readonly subscribe = (listener: () => void) => {
    this.#listeners.add(listener)
    return () => void this.#listeners.delete(listener)
  }

  /** Uploads files for the import, beside those on their way and those that are left from the last try. */
  add(importId: string, found: readonly FoundFile[]) {
    const before = this.#run?.importId === importId ? this.#run : undefined
    if (before && this.#upload?.active) {
      const waiting = new Set([...before.sending.keys(), ...before.queue.map(({ path }) => path)])
      const more = found.filter(({ path }) => !waiting.has(path))
      before.queue.push(...more)
      before.files += more.length
      before.bytes += sizeOf(more)
      this.#show(before)
      return
    }
    const left = before ? [...before.failed.map((failed) => failed.found), ...before.queue] : []
    // A file picked again may have changed since.
    const queue = [...new Map([...left, ...found].map((one) => [one.path, one])).values()]
    this.stop()
    const run: Run = {
      importId,
      controller: new AbortController(),
      queue,
      known: new Map(),
      sending: new Map(),
      failed: [],
      files: queue.length,
      filesDone: 0,
      bytes: sizeOf(queue),
      bytesDone: 0,
    }
    this.#run = run
    this.#show(run)
    void this.#work(run)
  }

  /** Tries again what the last try left. */
  retry() {
    if (this.#run && !this.#upload?.active) this.add(this.#run.importId, [])
  }

  /** Stops sending; what arrived stays on the server. */
  stop() {
    this.#run?.controller.abort()
    this.#run = undefined
    this.#upload = undefined
    this.#notify()
  }

  async #work(run: Run) {
    const { signal } = run.controller
    try {
      for (const file of await this.#transport.files(run.importId, signal)) run.known.set(file.name, file)
      do {
        await Promise.all(Array.from({ length: DEFAULT_CONCURRENCY }, () => this.#take(run)))
        if (run.queue.length === 0 && run.failed.length === 0) await this.#transport.scan(run.importId)
        // More may have been added meanwhile.
      } while (run.queue.length > 0)
      if (this.#run !== run) return
      if (run.failed.length === 0) this.stop()
      else this.#show(run, { active: false })
    } catch (error) {
      if (this.#run !== run) return
      run.controller.abort()
      this.#show(run, { active: false, error })
    }
  }

  async #take(run: Run) {
    for (let found = run.queue.shift(); found; found = run.queue.shift()) {
      try {
        await this.#send(run, found)
        run.filesDone += 1
        run.bytesDone += found.file.size
      } catch (error) {
        // It is still to be sent when the user tries again.
        if (run.controller.signal.aborted || (error instanceof ApiError && ENDS_ALL.has(error.code))) {
          run.queue.unshift(found)
          throw error
        }
        run.failed.push({ found, error })
      } finally {
        run.sending.delete(found.path)
        this.#show(run)
      }
    }
  }

  async #send(run: Run, found: FoundFile) {
    const { signal } = run.controller
    const { file, path } = found
    const onProgress = (sent: number) => {
      run.sending.set(path, sent)
      run.trouble = undefined
      this.#show(run)
    }
    const trouble = (kind: Trouble) => {
      run.trouble = kind
      this.#show(run)
    }
    run.sending.set(path, 0)
    this.#show(run)
    let known = run.known.get(path)
    if (known && known.bytes !== file.size) {
      // Another file of that name, or one that changed since.
      await this.#transport.remove(run.importId, known.id, signal)
      run.known.delete(path)
      known = undefined
    }
    if (known && known.receivedBytes === known.bytes) return
    let location = known && this.#transport.locationOf(run.importId, known.id)
    for (let failures = 0; ;) {
      try {
        const added =
          location === undefined && file.size <= CHUNK_BYTES
            ? await this.#transport.addWhole(run.importId, found, onProgress, signal)
            : await this.#transport.addInParts(run.importId, found, {
                location,
                onLocation: (created) => {
                  location = created
                },
                onOffset: onProgress,
                onProgress,
                onRetry: () => trouble('connection'),
                signal,
              })
        run.known.set(path, added)
        return
      } catch (error) {
        if (signal.aborted) throw error
        if (takesNothing(error)) {
          trouble(isApiError(error, ORIGINALS_UNAVAILABLE) ? 'originals' : 'space')
          await this.#sleep(HOLD_MS, signal)
          continue
        }
        // The answer to the first try was lost, but the file arrived.
        if (failures > 0 && isApiError(error, 'import_file_exists')) return
        const delay = RETRY_DELAYS_MS[failures]
        // Sending in parts has tried again by itself.
        if (location !== undefined || !recoverable(error) || delay === undefined) throw error
        failures += 1
        trouble('connection')
        await this.#sleep(delay, signal)
      }
    }
  }

  #show(run: Run, end: { active: boolean; error?: unknown } = { active: true }) {
    if (this.#run !== run) return
    this.#upload = {
      importId: run.importId,
      active: end.active,
      error: end.error,
      files: run.files,
      filesDone: run.filesDone,
      bytes: run.bytes,
      bytesSent: run.bytesDone + [...run.sending.values()].reduce((sum, sent) => sum + sent, 0),
      current: run.sending.keys().next().value,
      trouble: run.trouble,
      failed: run.failed.map(({ found, error }) => ({ path: found.path, error })),
    }
    this.#notify()
  }

  #notify() {
    for (const listener of this.#listeners) listener()
  }
}
