/** A resumable upload kept beyond the page's life, so picking the same file again continues it. */
export interface SavedUpload {
  /** The file's name, size and modification time, which tell it from others. */
  key: string
  name: string
  size: number
  location: string
  /** The album the file goes into once uploaded. */
  albumId?: string
  /** Bytes the server held when last asked. */
  offset: number
  savedAt: number
}

/** The server forgets an upload a day after its last request. */
export const KEEP_MS = 24 * 60 * 60 * 1000
const STORAGE_PREFIX = 'elea.uploads.'

export const fileKey = (file: File) => `${file.name}|${file.size}|${file.lastModified}`

const isCount = (value: unknown) => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0

function isSaved(value: unknown): value is SavedUpload {
  if (typeof value !== 'object' || value === null) return false
  if (!('key' in value && 'name' in value && 'size' in value && 'location' in value)) return false
  if (!('offset' in value && 'savedAt' in value)) return false
  const { key, name, size, location, offset, savedAt } = value
  const albumId = 'albumId' in value ? value.albumId : undefined
  return (
    (albumId === undefined || typeof albumId === 'string') &&
    typeof key === 'string' &&
    typeof name === 'string' &&
    typeof location === 'string' &&
    location.startsWith('/api/uploads/') &&
    isCount(size) &&
    isCount(offset) &&
    isCount(savedAt)
  )
}

/**
 * The resumable uploads of the signed-in user in the browser's storage. Storage is a convenience here: when the
 * browser refuses it, uploads go on and are only not kept.
 */
export class SavedUploads {
  readonly #storage: () => Storage | undefined
  readonly #now: () => number
  readonly #listeners = new Set<() => void>()
  #user: string | undefined
  #list: readonly SavedUpload[] = []

  constructor(storage: () => Storage | undefined, now: () => number = Date.now) {
    this.#storage = storage
    this.#now = now
  }

  /** Whose uploads to keep and show; `undefined` while nobody is signed in. */
  setUser(user: string | undefined) {
    if (user === this.#user) return
    this.#user = user
    this.#set(this.#read())
  }

  /** The current list, a new array after every change. */
  readonly list = (): readonly SavedUpload[] => this.#list

  readonly subscribe = (listener: () => void) => {
    this.#listeners.add(listener)
    return () => void this.#listeners.delete(listener)
  }

  find(file: File): SavedUpload | undefined {
    const key = fileKey(file)
    return this.#list.find((saved) => saved.key === key)
  }

  save(file: File, location: string, offset: number, albumId?: string) {
    const key = fileKey(file)
    const saved = { key, name: file.name, size: file.size, location, albumId, offset, savedAt: this.#now() }
    this.#write([...this.#list.filter((other) => other.key !== key), saved])
  }

  forget(key: string) {
    if (this.#list.some((saved) => saved.key === key)) this.#write(this.#list.filter((saved) => saved.key !== key))
  }

  #read(): SavedUpload[] {
    if (!this.#user) return []
    try {
      const parsed: unknown = JSON.parse(this.#storage()?.getItem(STORAGE_PREFIX + this.#user) ?? '[]')
      const oldest = this.#now() - KEEP_MS
      return Array.isArray(parsed) ? parsed.filter(isSaved).filter((saved) => saved.savedAt > oldest) : []
    } catch {
      return []
    }
  }

  #write(list: readonly SavedUpload[]) {
    if (!this.#user) return
    this.#set(list)
    try {
      const storage = this.#storage()
      if (list.length === 0) storage?.removeItem(STORAGE_PREFIX + this.#user)
      else storage?.setItem(STORAGE_PREFIX + this.#user, JSON.stringify(list))
    } catch {
      // Full or refused: the uploads still run, they only are not kept.
    }
  }

  #set(list: readonly SavedUpload[]) {
    this.#list = list
    for (const listener of this.#listeners) listener()
  }
}
