import {
  ApiError,
  FILE_UNREADABLE,
  INSUFFICIENT_STORAGE,
  isApiError,
  NETWORK_ERROR,
  ORIGINALS_UNAVAILABLE,
} from '@/lib/api/client'
import type { ResumableCallbacks } from '@/lib/upload/api'
import { recoverable } from '@/lib/upload/resumable'
import { fileKey } from '@/lib/upload/saved'

import { mayBeSent } from './files'

export type GuestFileStatus =
  /** Picked, but not sent off yet. */
  | 'chosen'
  | 'waiting'
  | 'sending'
  /** The connection broke off; it goes on shortly. */
  | 'resuming'
  /** The server cannot take it right now; it goes on by itself. */
  | 'held'
  | 'sent'
  | 'failed'

export interface GuestItem {
  readonly id: string
  readonly key: string
  readonly name: string
  readonly size: number
  readonly status: GuestFileStatus
  /** Bytes the server holds or is receiving. */
  readonly sent: number
  /** Why it failed. */
  readonly error?: ApiError
}

export interface GuestSending {
  readonly items: readonly GuestItem[]
  /** Why nothing can be sent through the link any more, or not before its password is entered. */
  readonly halted?: ApiError
}

/** What the sender needs from the server; the browser's is in `./api`, tests pass their own. */
export interface GuestTransport {
  /** Opens a batch under the guest's name and answers with its id. */
  begin: (name: string) => Promise<string>
  send: (batch: string, file: File, callbacks: ResumableCallbacks) => Promise<void>
  cancel: (location: string) => Promise<void>
}

/** Few enough for the guests of a party to share its network. */
export const AT_ONCE = 2
/** How long to rest after the server took nothing. */
export const REST_MS = 15_000

/** Nothing else gets through after these either. */
const HALTS = new Set([
  'link_password_required',
  'adding_not_allowed',
  'link_not_found',
  'link_full',
  'invalid_guest_name',
])
/** Sending the file again changes nothing. */
const REFUSED = new Set(['unsupported_media', 'payload_too_large', FILE_UNREADABLE])
const BUSY = new Set(['too_many_attempts', INSUFFICIENT_STORAGE, ORIGINALS_UNAVAILABLE])
/** The server let go of what came long ago. */
const FORGOTTEN = new Set(['guest_batch_not_found', 'guest_file_not_found'])

const UNDER_WAY: ReadonlySet<GuestFileStatus> = new Set(['waiting', 'sending', 'resuming', 'held'])

export const isUnderWay = (item: GuestItem) => UNDER_WAY.has(item.status)
export const canRetry = (item: GuestItem) =>
  item.status === 'failed' && !(item.error !== undefined && REFUSED.has(item.error.code))

interface Job {
  file: File
  /** What the server holds of it. */
  location?: string
  controller?: AbortController
  /** It was begun afresh after the server had forgotten it. */
  again?: boolean
}

const asApiError = (error: unknown) =>
  error instanceof ApiError ? error : new ApiError(0, FILE_UNREADABLE, String(error))

/** Whether the browser still gets at the file; a phone may have moved or deleted it since it was picked. */
const isReadable = (file: File) =>
  file
    .slice(0, 1)
    .arrayBuffer()
    .then(
      () => true,
      () => false,
    )

/**
 * The files a guest sends through a link. It does not give up on a lost connection or a busy server, but rests and goes
 * on, as nobody at a party watches the progress. React reads it through `subscribe` and `state`.
 */
export class GuestSender {
  readonly #transport: GuestTransport
  readonly #jobs = new Map<string, Job>()
  readonly #listeners = new Set<() => void>()
  #state: GuestSending = { items: [] }
  #name = ''
  #batch: Promise<string> | undefined
  /** Runs while the sender rests. */
  #rest: ReturnType<typeof setTimeout> | undefined
  #running = 0
  #nextId = 0

  constructor(transport: GuestTransport) {
    this.#transport = transport
  }

  readonly state = (): GuestSending => this.#state

  readonly subscribe = (listener: () => void) => {
    this.#listeners.add(listener)
    return () => void this.#listeners.delete(listener)
  }

  /** Puts files on the list, each once; those the server would refuse say so at once. */
  choose(files: Iterable<File>, maxBytes: number) {
    const known = new Set(this.#state.items.map((item) => item.key))
    const added: GuestItem[] = []
    for (const file of files) {
      const key = fileKey(file)
      if (known.has(key)) continue
      known.add(key)
      this.#nextId += 1
      const id = `file-${this.#nextId}`
      const code =
        file.size === 0 || !mayBeSent(file)
          ? 'unsupported_media'
          : file.size > maxBytes
            ? 'payload_too_large'
            : undefined
      if (code === undefined) this.#jobs.set(id, { file })
      const error = code === undefined ? undefined : new ApiError(0, code, `${file.name} is not sent`)
      added.push({ id, key, name: file.name, size: file.size, status: error ? 'failed' : 'chosen', sent: 0, error })
    }
    if (added.length > 0) this.#setItems([...this.#state.items, ...added])
  }

  /** Sends off what was chosen, as files of `name`. */
  start(name: string) {
    if (name !== this.#name) this.#batch = undefined
    this.#name = name
    this.#setItems(this.#state.items.map((item) => (item.status === 'chosen' ? { ...item, status: 'waiting' } : item)))
    this.resume()
  }

  /** Goes on at once: after the password was entered, when the connection is back, or because the guest asks for it. */
  resume() {
    clearTimeout(this.#rest)
    this.#rest = undefined
    const items = this.#state.items.map((item): GuestItem =>
      item.status === 'held' ? { ...item, status: 'waiting' } : item,
    )
    this.#set({ items })
    this.#pump()
  }

  /** Tries again what failed, unless it would only fail once more. */
  retry() {
    this.#setItems(
      this.#state.items.map((item) =>
        canRetry(item) ? { ...item, status: 'waiting', sent: 0, error: undefined } : item,
      ),
    )
    this.resume()
  }

  /** Takes a file that has not arrived yet off the list, and what the server has of it with it. */
  remove(id: string) {
    const job = this.#jobs.get(id)
    this.#jobs.delete(id)
    this.#setItems(this.#state.items.filter((item) => item.id !== id))
    job?.controller?.abort()
    // The server deletes what never arrived whole by itself a day later.
    if (job?.location !== undefined) this.#transport.cancel(job.location).catch(() => undefined)
  }

  #set(state: GuestSending) {
    this.#state = state
    for (const listener of this.#listeners) listener()
  }

  #setItems(items: readonly GuestItem[]) {
    this.#set({ ...this.#state, items })
  }

  #update(id: string, change: Partial<GuestItem>) {
    this.#setItems(this.#state.items.map((item) => (item.id === id ? { ...item, ...change } : item)))
  }

  #pump() {
    while (this.#rest === undefined && this.#state.halted === undefined && this.#running < AT_ONCE) {
      const next = this.#state.items.find((item) => item.status === 'waiting')
      const job = next && this.#jobs.get(next.id)
      if (!next || !job) return
      this.#running += 1
      this.#update(next.id, { status: 'sending' })
      void this.#run(next.id, job).finally(() => {
        this.#running -= 1
        this.#pump()
      })
    }
  }

  #begin(): Promise<string> {
    if (this.#batch) return this.#batch
    const batch = this.#transport.begin(this.#name)
    this.#batch = batch
    batch.catch(() => {
      if (this.#batch === batch) this.#batch = undefined
    })
    return batch
  }

  async #run(id: string, job: Job) {
    const controller = new AbortController()
    const { signal } = controller
    job.controller = controller
    const opened = this.#begin()
    try {
      const batch = await opened
      signal.throwIfAborted()
      await this.#transport.send(batch, job.file, {
        location: job.location,
        onLocation: (location) => {
          job.location = location
        },
        onOffset: () => undefined,
        onProgress: (sent) => this.#update(id, { status: 'sending', sent }),
        onRetry: () => this.#update(id, { status: 'resuming' }),
        signal,
      })
      this.#jobs.delete(id)
      this.#update(id, { status: 'sent', sent: job.file.size })
    } catch (error) {
      if (!signal.aborted) await this.#failed(id, job, opened, error, signal)
    } finally {
      if (job.controller === controller) job.controller = undefined
    }
  }

  async #failed(id: string, job: Job, opened: Promise<string>, error: unknown, signal: AbortSignal) {
    if (isApiError(error) && HALTS.has(error.code)) {
      this.#halt(error)
      return
    }
    if (isApiError(error) && FORGOTTEN.has(error.code) && !job.again) {
      // Another file may have opened a new batch by now.
      if (error.code === 'guest_batch_not_found' && this.#batch === opened) this.#batch = undefined
      job.again = true
      job.location = undefined
      this.#update(id, { status: 'waiting', sent: 0 })
      return
    }
    // The browser says of a file it cannot read any more only that the request failed.
    const lost = isApiError(error, NETWORK_ERROR) && !(await isReadable(job.file))
    if (signal.aborted) return
    if (isApiError(error) && !lost && (recoverable(error) || BUSY.has(error.code))) {
      this.#update(id, { status: 'held' })
      this.#rest ??= setTimeout(() => this.resume(), REST_MS)
      return
    }
    job.location = undefined
    this.#update(id, {
      status: 'failed',
      sent: 0,
      error: lost ? new ApiError(0, FILE_UNREADABLE, `${job.file.name} is gone`) : asApiError(error),
    })
  }

  /** Stops everything; what the server has of the files stays for when it goes on. */
  #halt(error: ApiError) {
    clearTimeout(this.#rest)
    this.#rest = undefined
    for (const job of this.#jobs.values()) job.controller?.abort()
    const items = this.#state.items.map((item): GuestItem => (isUnderWay(item) ? { ...item, status: 'waiting' } : item))
    this.#set({ items, halted: error })
  }
}

export interface GuestSummary {
  /** How many files are chosen but not sent off. */
  chosen: number
  /** All the others, whether they arrived or not. */
  total: number
  sent: number
  underWay: number
  failed: number
  /** Of those that have not failed, by bytes, from 0 to 1. */
  progress: number
}

export function summarize(items: readonly GuestItem[]): GuestSummary {
  const count = (status: GuestFileStatus) => items.filter((item) => item.status === status).length
  const going = items.filter((item) => isUnderWay(item) || item.status === 'sent')
  const [size, sent] = [
    going.reduce((sum, item) => sum + item.size, 0),
    going.reduce((sum, item) => sum + item.sent, 0),
  ]
  return {
    chosen: count('chosen'),
    total: items.length - count('chosen'),
    sent: count('sent'),
    underWay: items.filter(isUnderWay).length,
    failed: count('failed'),
    progress: size > 0 ? sent / size : 0,
  }
}
