import { describe, expect, it, vi } from 'vitest'

import { fileKey, KEEP_MS, SavedUploads } from './saved'

/** A `Storage` over a map, which can be told to refuse writes. */
function memoryStorage(entries: Record<string, string> = {}) {
  const map = new Map(Object.entries(entries))
  let refuse = false
  const storage = {
    get length() {
      return map.size
    },
    clear: () => map.clear(),
    key: (index: number) => [...map.keys()][index] ?? null,
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => {
      if (refuse) throw new DOMException('full', 'QuotaExceededError')
      map.set(key, value)
    },
    removeItem: (key: string) => void map.delete(key),
  } satisfies Storage
  return { storage, map, refuse: () => (refuse = true) }
}

const NOW = 1_800_000_000_000
const file = (name: string, size = 100) => new File([new Uint8Array(size)], name, { lastModified: 1_700_000_000_000 })

describe('SavedUploads', () => {
  it('keeps uploads per user and finds them by the file’s name, size and modification time', () => {
    const { storage, map } = memoryStorage()
    const saved = new SavedUploads(
      () => storage,
      () => NOW,
    )
    const big = file('big.mov')

    saved.setUser('anna')
    saved.save(big, '/api/uploads/u1', 0)
    saved.save(big, '/api/uploads/u1', 40)

    expect(saved.find(big)).toMatchObject({ location: '/api/uploads/u1', offset: 40, savedAt: NOW })
    expect(saved.find(file('big.mov', 101))).toBeUndefined()
    expect(saved.find(new File([new Uint8Array(100)], 'big.mov', { lastModified: 1 }))).toBeUndefined()
    expect(saved.list()).toHaveLength(1)
    expect([...map.keys()]).toEqual(['elea.uploads.anna'])

    saved.setUser('ben')
    expect(saved.list()).toEqual([])
    expect(saved.find(big)).toBeUndefined()

    saved.setUser('anna')
    expect(saved.find(big)?.offset).toBe(40)
  })

  it('keeps the album an upload goes into across pages', () => {
    const { storage } = memoryStorage()
    const now = () => NOW
    const big = file('big.mov')
    const saved = new SavedUploads(() => storage, now)
    saved.setUser('anna')

    saved.save(big, '/api/uploads/u1', 10, 'album')
    const later = new SavedUploads(() => storage, now)
    later.setUser('anna')

    expect(later.find(big)).toMatchObject({ location: '/api/uploads/u1', albumId: 'album' })
  })

  it('keeps nothing while nobody is signed in', () => {
    const { storage, map } = memoryStorage()
    const saved = new SavedUploads(
      () => storage,
      () => NOW,
    )
    saved.save(file('big.mov'), '/api/uploads/u1', 0)
    expect(saved.list()).toEqual([])
    expect(map.size).toBe(0)
  })

  it('forgets an upload and removes the entry with the last one', () => {
    const { storage, map } = memoryStorage()
    const saved = new SavedUploads(
      () => storage,
      () => NOW,
    )
    saved.setUser('anna')
    const [a, b] = [file('a.mov'), file('b.mov')]
    saved.save(a, '/api/uploads/u1', 0)
    saved.save(b, '/api/uploads/u2', 0)

    saved.forget(fileKey(a))
    expect(saved.list().map((upload) => upload.name)).toEqual(['b.mov'])
    saved.forget(fileKey(b))
    expect(map.size).toBe(0)
  })

  it('drops uploads the server has forgotten and entries that are not uploads', () => {
    const fresh = { key: 'a|1|1', name: 'a.mov', size: 1, location: '/api/uploads/u1', offset: 0, savedAt: NOW - 1000 }
    const stale = { ...fresh, key: 'b|1|1', name: 'b.mov', savedAt: NOW - KEEP_MS }
    const foreign = { ...fresh, key: 'c|1|1', location: 'https://example.com/upload' }
    const broken = { ...fresh, key: 'd|1|1', offset: -1 }
    const forAlbum = { ...fresh, key: 'e|1|1', albumId: 'album' }
    const badAlbum = { ...fresh, key: 'f|1|1', albumId: 7 }
    const { storage } = memoryStorage({
      'elea.uploads.anna': JSON.stringify([fresh, stale, foreign, broken, forAlbum, badAlbum, 'x', null]),
      'elea.uploads.ben': '{not json',
      'elea.uploads.cleo': '{"key": "a"}',
    })
    const saved = new SavedUploads(
      () => storage,
      () => NOW,
    )

    saved.setUser('anna')
    expect(saved.list()).toEqual([fresh, forAlbum])
    saved.setUser('ben')
    expect(saved.list()).toEqual([])
    saved.setUser('cleo')
    expect(saved.list()).toEqual([])
  })

  it('goes on without keeping anything when the browser refuses its storage', () => {
    const { storage, refuse } = memoryStorage()
    refuse()
    const saved = new SavedUploads(
      () => storage,
      () => NOW,
    )
    saved.setUser('anna')
    saved.save(file('a.mov'), '/api/uploads/u1', 0)
    expect(saved.list()).toHaveLength(1)

    const blocked = new SavedUploads(
      () => {
        throw new DOMException('denied', 'SecurityError')
      },
      () => NOW,
    )
    blocked.setUser('anna')
    blocked.save(file('a.mov'), '/api/uploads/u1', 0)
    expect(blocked.list()).toHaveLength(1)
  })

  it('tells subscribers about every change with a new list, until they unsubscribe', () => {
    const { storage } = memoryStorage()
    const saved = new SavedUploads(
      () => storage,
      () => NOW,
    )
    const listener = vi.fn()
    const unsubscribe = saved.subscribe(listener)
    const before = saved.list()

    saved.setUser('anna')
    saved.save(file('a.mov'), '/api/uploads/u1', 0)
    expect(listener).toHaveBeenCalledTimes(2)
    expect(saved.list()).not.toBe(before)

    saved.forget('unknown')
    expect(listener).toHaveBeenCalledTimes(2)
    unsubscribe()
    saved.forget(fileKey(file('a.mov')))
    expect(listener).toHaveBeenCalledTimes(2)
  })
})
