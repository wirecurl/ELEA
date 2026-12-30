import { ApiError, takesNothing } from '@/lib/api/client'
import type { Uploaded } from '@/lib/api/schema.gen'

import type { ResumableCallbacks } from './api'
import { recoverable } from './resumable'
import { fileKey } from './saved'

export type UploadStatus =
  | 'waiting'
  | 'checking'
  | 'uploading'
  | 'resuming'
  /** The server has no space for it now; it is sent again by itself. */
  | 'held'
  | 'added'
  | 'present'
  | 'failed'

export interface UploadItem {
  readonly id: string
  /** The file's name, size and modification time; see `fileKey`. */
  readonly key: string
  readonly name: string
  readonly size: number
  readonly status: UploadStatus
  /** Bytes the server holds or is receiving. */
  readonly sent: number
  /** Why the upload failed or is held. */
  readonly error?: unknown
  /** The album the file goes into once uploaded. */
  readonly albumId?: string
  /** The asset that holds the file, once finished; unknown when the check found the file without uploading it. */
  readonly assetId?: string
}

/** What the queue needs from the server; the browser's is in `./api`, tests pass their own. */
export interface UploadTransport {
  sha256: (file: File) => Promise<string | undefined>
  isKnown: (file: File, sha256: string) => Promise<boolean>
  uploadPlain: (file: File, onProgress: (sent: number) => void, signal: AbortSignal) => Promise<Uploaded>
  uploadInParts: (file: File, callbacks: ResumableCallbacks) => Promise<Uploaded>
  cancelUpload: (location: string) => Promise<void>
}

/** Where resumable uploads are kept beyond the page's life, with their album; the browser's is `SavedUploads`. */
export interface UploadMemory {
  find: (file: File) => { location: string; albumId?: string } | undefined
  save: (file: File, location: string, offset: number, albumId?: string) => void
  forget: (key: string) => void
}

export interface UploadQueueOptions {
  transport: UploadTransport
  memory?: UploadMemory
  /** Uploads that run at once. */
  concurrency?: number
  /** How long the queue rests after the server took nothing. */
  holdMs?: number
  /** Larger files go up in resumable parts and skip the check, since hashing them needs the whole file in memory. */
  largeFileBytes?: number
}

export const DEFAULT_CONCURRENCY = 3
export const LARGE_FILE_BYTES = 64 * 1024 * 1024
export const HOLD_MS = 5 * 60 * 1000

const ACTIVE: ReadonlySet<UploadStatus> = new Set(['waiting', 'checking', 'uploading', 'resuming', 'held'])
const FINISHED: ReadonlySet<UploadStatus> = new Set(['added', 'present'])

export const isActive = (item: UploadItem) => ACTIVE.has(item.status)
export const isFinished = (item: UploadItem) => FINISHED.has(item.status)

interface Job {
  file: File
  albumId?: string
  /** The resumable upload on the server, kept so a retry continues it. */
  location?: string
  /** The upload was continued from the memory, which may name one the server no longer has. */
  remembered?: boolean
  controller?: AbortController
}

/**
 * Files waiting for, going through or done with their upload. It lives outside React, so uploads go on while the
 * user moves around the app; components read it through `subscribe` and `items`.
 */
export class UploadQueue {
  #items: readonly UploadItem[] = []
  readonly #jobs = new Map<string, Job>()
  readonly #listeners = new Set<() => void>()
  readonly #uploadListeners = new Set<(uploaded: Uploaded) => void>()
  /** The assets of finished uploads per album, until `takeReadyAlbums` hands them out; the list may drop them first. */
  readonly #albumAssets = new Map<string, Set<string>>()
  readonly #transport: UploadTransport
  readonly #memory: UploadMemory | undefined
  readonly #concurrency: number
  readonly #largeFileBytes: number
  readonly #holdMs: number
  /** Runs while the server has no space; no upload starts until it ends. */
  #hold: ReturnType<typeof setTimeout> | undefined
  #running = 0
  #nextId = 0

  constructor({
    transport,
    memory,
    concurrency = DEFAULT_CONCURRENCY,
    largeFileBytes = LARGE_FILE_BYTES,
    holdMs = HOLD_MS,
  }: UploadQueueOptions) {
    this.#transport = transport
    this.#memory = memory
    this.#concurrency = concurrency
    this.#largeFileBytes = largeFileBytes
    this.#holdMs = holdMs
  }

  /** The current list; a new array after every change, so it can serve as a React snapshot. */
  readonly items = (): readonly UploadItem[] => this.#items

  readonly subscribe = (listener: () => void) => {
    this.#listeners.add(listener)
    return () => void this.#listeners.delete(listener)
  }

  /** Called for every file that added to the library, not for those it held already. */
  onUploaded(listener: (uploaded: Uploaded) => void) {
    this.#uploadListeners.add(listener)
    return () => void this.#uploadListeners.delete(listener)
  }

  /**
   * Queues files, with `albumId` to put them into that album too. A file that continues a remembered upload keeps the
   * album it was meant for.
   */
  add(files: Iterable<File>, albumId?: string) {
    const added: UploadItem[] = []
    for (const file of files) {
      this.#nextId += 1
      const id = `upload-${this.#nextId}`
      const remembered = file.size > this.#largeFileBytes ? this.#memory?.find(file) : undefined
      const album = albumId ?? remembered?.albumId
      const location = remembered?.location
      this.#jobs.set(id, { file, albumId: album, location, remembered: location !== undefined })
      added.push({
        id,
        key: fileKey(file),
        name: file.name,
        size: file.size,
        status: 'waiting',
        sent: 0,
        albumId: album,
      })
    }
    if (added.length === 0) return
    this.#set([...this.#items, ...added])
    this.#release()
  }

  /** Tries a failed file again, or all that are held as soon as one of them is asked for. */
  retry(id: string) {
    const status = this.#find(id)?.status
    if (status === 'held') this.#release()
    if (status !== 'failed') return
    this.#update(id, { status: 'waiting', error: undefined })
    this.#pump()
  }

  /** Keeps the file for later. The others would fail as well, so the queue rests with it. */
  #holdBack(id: string, error: unknown) {
    // Only an upload in parts keeps on the server what was sent of it.
    const kept = this.#jobs.get(id)?.location !== undefined
    this.#update(id, { status: 'held', error, ...(!kept && { sent: 0 }) })
    this.#hold ??= setTimeout(() => this.#release(), this.#holdMs)
  }

  /** Goes on, whether the queue rested or not. */
  #release() {
    clearTimeout(this.#hold)
    this.#hold = undefined
    this.#set(
      this.#items.map((item) => (item.status === 'held' ? { ...item, status: 'waiting', error: undefined } : item)),
    )
    this.#pump()
  }

  /** Stops the upload if it runs, drops what the server has of it and takes it off the list. */
  cancel(id: string) {
    const job = this.#jobs.get(id)
    this.#jobs.delete(id)
    this.#set(this.#items.filter((item) => item.id !== id))
    if (!job) return
    this.#memory?.forget(fileKey(job.file))
    job.controller?.abort()
    // The server removes an abandoned upload a day after its last request anyway.
    if (job.location) this.#transport.cancelUpload(job.location).catch(() => undefined)
  }

  cancelAll() {
    for (const item of this.#items) if (isActive(item) || item.status === 'failed') this.cancel(item.id)
  }

  clearFinished() {
    this.#set(this.#items.filter((item) => !isFinished(item)))
  }

  /**
   * The assets uploaded into each album none of whose uploads still runs, each handed out once. An upload that failed
   * or is held comes with the next.
   */
  takeReadyAlbums(): { albumId: string; assetIds: string[] }[] {
    const ready: { albumId: string; assetIds: string[] }[] = []
    for (const [albumId, assets] of this.#albumAssets) {
      const runs = (item: UploadItem) => isActive(item) && item.status !== 'held'
      if (this.#items.some((item) => item.albumId === albumId && runs(item))) continue
      this.#albumAssets.delete(albumId)
      ready.push({ albumId, assetIds: [...assets] })
    }
    return ready
  }

  #find(id: string) {
    return this.#items.find((item) => item.id === id)
  }

  #set(items: readonly UploadItem[]) {
    this.#items = items
    for (const listener of this.#listeners) listener()
  }

  #update(id: string, change: Partial<UploadItem>) {
    if (!this.#find(id)) return
    this.#set(this.#items.map((item) => (item.id === id ? { ...item, ...change } : item)))
  }

  #pump() {
    while (this.#hold === undefined && this.#running < this.#concurrency) {
      const next = this.#items.find((item) => item.status === 'waiting')
      if (!next) return
      this.#running += 1
      this.#update(next.id, { status: 'checking', sent: 0 })
      void this.#run(next.id).finally(() => {
        this.#running -= 1
        this.#pump()
      })
    }
  }

  async #run(id: string) {
    const job = this.#jobs.get(id)
    if (!job) return
    const controller = new AbortController()
    job.controller = controller
    const { signal } = controller
    const { file } = job
    try {
      const uploaded =
        file.size > this.#largeFileBytes ? await this.#inParts(id, job, signal) : await this.#plain(id, job, signal)
      this.#jobs.delete(id)
      this.#memory?.forget(fileKey(file))
      if (uploaded && job.albumId !== undefined) {
        const assets = this.#albumAssets.get(job.albumId) ?? new Set()
        this.#albumAssets.set(job.albumId, assets.add(uploaded.assetId))
      }
      if (!uploaded) {
        this.#update(id, { status: 'present', sent: file.size })
        return
      }
      this.#update(id, {
        status: uploaded.outcome === 'alreadyPresent' ? 'present' : 'added',
        sent: file.size,
        assetId: uploaded.assetId,
      })
      if (uploaded.outcome !== 'alreadyPresent') for (const listener of this.#uploadListeners) listener(uploaded)
    } catch (error) {
      if (signal.aborted) return
      if (takesNothing(error)) {
        this.#holdBack(id, error)
        return
      }
      if (!recoverable(error)) {
        job.location = undefined
        this.#memory?.forget(fileKey(file))
      }
      this.#update(id, { status: 'failed', error })
    } finally {
      job.controller = undefined
    }
  }

  /**
   * `undefined` when the check found the file on the server. A file for an album skips the check: only the upload's
   * answer names the asset that holds it.
   */
  async #plain(id: string, { file, albumId }: Job, signal: AbortSignal): Promise<Uploaded | undefined> {
    if (albumId === undefined) {
      const hash = await this.#transport.sha256(file)
      signal.throwIfAborted()
      if (hash && (await this.#transport.isKnown(file, hash))) return undefined
      signal.throwIfAborted()
    }
    this.#update(id, { status: 'uploading' })
    return this.#transport.uploadPlain(file, (sent) => this.#update(id, { sent }), signal)
  }

  async #inParts(id: string, job: Job, signal: AbortSignal): Promise<Uploaded> {
    this.#update(id, { status: 'uploading' })
    const { file } = job
    try {
      return await this.#transport.uploadInParts(file, {
        location: job.location,
        onLocation: (location) => {
          job.location = location
          this.#memory?.save(file, location, 0, job.albumId)
        },
        onOffset: (offset) => {
          if (job.location) this.#memory?.save(file, job.location, offset, job.albumId)
        },
        onProgress: (sent) => this.#update(id, { status: 'uploading', sent }),
        onRetry: () => this.#update(id, { status: 'resuming' }),
        signal,
      })
    } catch (error) {
      // The server forgets an upload after a day, and knows only the user's own: start afresh.
      if (!job.remembered || !(error instanceof ApiError) || error.status !== 404) throw error
      job.remembered = false
      job.location = undefined
      this.#memory?.forget(fileKey(file))
      return this.#inParts(id, job, signal)
    }
  }
}

export interface UploadSummary {
  total: number
  /** Added, or held by the server already. */
  finished: number
  present: number
  failed: number
  active: number
  /** Overall progress from 0 to 1, by bytes, of the files that have not failed. */
  progress: number
}

export function summarize(items: readonly UploadItem[]): UploadSummary {
  let [finished, present, failed, active, size, sent] = [0, 0, 0, 0, 0, 0]
  for (const item of items) {
    if (item.status === 'failed') {
      failed += 1
      continue
    }
    if (isFinished(item)) finished += 1
    if (item.status === 'present') present += 1
    if (isActive(item)) active += 1
    size += item.size
    sent += isFinished(item) ? item.size : item.sent
  }
  return { total: items.length, finished, present, failed, active, progress: size > 0 ? sent / size : 1 }
}
