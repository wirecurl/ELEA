import { afterEach, describe, expect, it, vi } from 'vitest'

import { getLocale } from '@/paraglide/runtime'
import { albumOf } from '@/test/albums'

import { sortedAlbums } from './albums'

vi.mock('@/paraglide/runtime', async (original) => ({
  ...(await original<typeof import('@/paraglide/runtime')>()),
  getLocale: vi.fn(() => 'en'),
}))

afterEach(() => vi.mocked(getLocale).mockReturnValue('en'))

const album = (name: string, newestLocal: string | null = null) => albumOf({ id: name, name, newestLocal })
const names = (albums: ReturnType<typeof sortedAlbums>) => albums.map(({ name }) => name)

describe('sortedAlbums', () => {
  const albums = [
    album('Trip 10', '2024-05-01T10:00:00.000000000'),
    album('trip 9'),
    album('Übersee', '2026-01-01T00:00:00.000000000'),
    album('Zoo', '2024-05-01T09:59:59.000000000'),
  ]

  it('keeps the order of the server for when they were created', () => {
    expect(sortedAlbums(albums, 'created')).toBe(albums)
  })

  it('goes by name as people read it, numbers by their value', () => {
    vi.mocked(getLocale).mockReturnValue('de')
    expect(names(sortedAlbums(albums, 'name'))).toEqual(['trip 9', 'Trip 10', 'Übersee', 'Zoo'])
  })

  it('has the newest photo first and albums without any last', () => {
    expect(names(sortedAlbums(albums, 'newest'))).toEqual(['Übersee', 'Trip 10', 'Zoo', 'trip 9'])
  })
})
