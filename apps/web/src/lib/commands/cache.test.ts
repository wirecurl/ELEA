import { QueryClient } from '@tanstack/react-query'
import { describe, expect, it } from 'vitest'

import { pinsQuery } from '@/lib/api/endpoints'
import type { Asset, Command, Pin, TimelineAsset } from '@/lib/api/schema.gen'
import { bucket, detail, entry } from '@/test/timeline'

import { applyOptimistic, invalidateAfter } from './cache'

const month = (view: string, place: number | null = null) => [
  'timeline',
  view,
  'all',
  place,
  null,
  null,
  null,
  null,
  'month',
  '2024-06',
]
const ids = (assets: TimelineAsset[] | undefined) => assets?.map((asset) => asset.id)

function seeded() {
  const queryClient = new QueryClient()
  queryClient.setQueryData(month('library'), [entry('a', '2024-06', 3), entry('b', '2024-06', 2)])
  queryClient.setQueryData(month('favourites'), [entry('a', '2024-06', 3, { favourite: true })])
  queryClient.setQueryData(month('archive'), [entry('c', '2024-06', 1)])
  queryClient.setQueryData(month('library', 7), [entry('a', '2024-06', 3)])
  queryClient.setQueryData(
    ['timeline', 'library', 'all', null, null, null, null, null, 'buckets'],
    [bucket('2024-06', 2)],
  )
  queryClient.setQueryData(['assets', 'a'], detail(entry('a', '2024-06', 3, { favourite: true })))
  return queryClient
}

describe('applyOptimistic', () => {
  it('shows a favourite change at once and takes it back', async () => {
    const queryClient = seeded()

    const rollback = await applyOptimistic(queryClient, {
      type: 'setFavourite',
      assetIds: ['a', 'b'],
      favourite: false,
    })

    const library = queryClient.getQueryData<TimelineAsset[]>(month('library'))
    expect(library?.map((asset) => asset.favourite)).toEqual([false, false])
    expect(queryClient.getQueryData<TimelineAsset[]>(month('favourites'))).toEqual([])
    expect(queryClient.getQueryData<Asset>(['assets', 'a'])?.favourite).toBe(false)

    rollback()
    expect(ids(queryClient.getQueryData(month('favourites')))).toEqual(['a'])
    expect(queryClient.getQueryData<Asset>(['assets', 'a'])?.favourite).toBe(true)
    expect(queryClient.getQueryData<TimelineAsset[]>(month('library'))?.map((asset) => asset.favourite)).toEqual([
      false,
      false,
    ])
  })

  it('keeps a new favourite in every view', async () => {
    const queryClient = seeded()

    await applyOptimistic(queryClient, { type: 'setFavourite', assetIds: ['b'], favourite: true })

    expect(queryClient.getQueryData<TimelineAsset[]>(month('library'))?.[1]?.favourite).toBe(true)
  })

  it('moves archived assets out of the library, its places and the favourites, and restored ones out of the archive', async () => {
    const queryClient = seeded()

    await applyOptimistic(queryClient, { type: 'setArchived', assetIds: ['a'], archived: true })
    expect(ids(queryClient.getQueryData(month('library')))).toEqual(['b'])
    expect(ids(queryClient.getQueryData(month('library', 7)))).toEqual([])
    expect(ids(queryClient.getQueryData(month('favourites')))).toEqual([])
    expect(queryClient.getQueryData<Asset>(['assets', 'a'])?.archived).toBe(true)

    await applyOptimistic(queryClient, { type: 'setArchived', assetIds: ['c'], archived: false })
    expect(ids(queryClient.getQueryData(month('archive')))).toEqual([])
  })

  it('shows stars and keywords at once, as the server will answer them', async () => {
    const queryClient = seeded()
    const shown = () => queryClient.getQueryData<Asset>(['assets', 'a'])
    queryClient.setQueryData(['assets', 'a'], detail(entry('a', '2024-06', 3), { rating: 2, keywords: ['See', 'Zoo'] }))

    await applyOptimistic(queryClient, { type: 'setRating', assetIds: ['a'], rating: null })
    const rollback = await applyOptimistic(queryClient, {
      type: 'changeKeywords',
      assetIds: ['a'],
      add: ['Berg', 'SEE', 'zoo'],
      remove: ['ZOO'],
    })

    expect(shown()).toMatchObject({ rating: null, keywords: ['Berg', 'See', 'zoo'] })
    rollback()
    expect(shown()?.keywords).toEqual(['See', 'Zoo'])
  })

  it('leaves the cache alone for commands whose outcome only the server knows', async () => {
    const queryClient = seeded()
    const before = queryClient.getQueryData(month('library'))

    const rollback = await applyOptimistic(queryClient, { type: 'trash', assetIds: ['a'] })
    rollback()

    expect(queryClient.getQueryData(month('library'))).toBe(before)
  })
})

describe('applyOptimistic to the pins', () => {
  const album: Pin = { kind: 'album', albumId: 'a' }
  const raw: Pin = { kind: 'collection', collection: 'raw' }

  it('shows a change at once and takes it back', async () => {
    const queryClient = new QueryClient()
    queryClient.setQueryData(pinsQuery.queryKey, [album, raw])

    const rollback = await applyOptimistic(queryClient, { type: 'movePin', pin: raw, before: album })
    expect(queryClient.getQueryData(pinsQuery.queryKey)).toEqual([raw, album])

    rollback()
    expect(queryClient.getQueryData(pinsQuery.queryKey)).toEqual([album, raw])
  })

  it('makes up no list of what is not known yet', async () => {
    const queryClient = new QueryClient()

    const rollback = await applyOptimistic(queryClient, { type: 'pin', pin: raw })
    rollback()

    expect(queryClient.getQueryData(pinsQuery.queryKey)).toBeUndefined()
  })
})

describe('invalidateAfter', () => {
  const stale = (queryClient: QueryClient, key: unknown[]) => queryClient.getQueryState(key)?.isInvalidated

  it('refetches what the command touched and nothing else', async () => {
    const queryClient = seeded()
    queryClient.setQueryData(['albums'], [])
    queryClient.setQueryData(['trash'], [])
    queryClient.setQueryData(['notices'], [])
    queryClient.setQueryData(['assets', 'b'], detail(entry('b', '2024-06')))

    await invalidateAfter(queryClient, { type: 'setCaption', assetId: 'a', caption: 'Lake' })
    expect([stale(queryClient, ['assets', 'a']), stale(queryClient, ['assets', 'b'])]).toEqual([true, false])
    expect(stale(queryClient, month('library'))).toBe(false)

    await invalidateAfter(queryClient, { type: 'renameAlbum', albumId: 'x', name: 'Summer' })
    expect([stale(queryClient, ['albums']), stale(queryClient, ['trash'])]).toEqual([true, false])
    expect(stale(queryClient, ['notices'])).toBe(false)

    await invalidateAfter(queryClient, { type: 'restore', assetIds: ['b'] })
    expect([
      stale(queryClient, ['trash']),
      stale(queryClient, ['notices']),
      stale(queryClient, month('archive')),
      stale(queryClient, ['assets', 'b']),
    ]).toEqual([true, true, true, true])
  })

  it('refetches what depends on keywords', async () => {
    const queryClient = seeded()
    queryClient.setQueryData(['albums'], [])
    queryClient.setQueryData(['timeline', 'keywords'], [])
    const search = ['timeline', 'search', { keywords: ['Zoo'] }]
    queryClient.setQueryData(search, [])

    await invalidateAfter(queryClient, { type: 'changeKeywords', assetIds: ['a'], add: ['Zoo'] })

    expect(
      [['assets', 'a'], ['albums'], ['timeline', 'keywords'], search, month('library')].map((key) =>
        stale(queryClient, key),
      ),
    ).toEqual([true, true, true, true, false])

    queryClient.setQueryData(search, [])
    await invalidateAfter(queryClient, { type: 'setRating', assetIds: ['a'], rating: 3 })
    expect(stale(queryClient, search)).toBe(true)
  })

  it('refetches the albums when people change, whom a smart one may look for', async () => {
    const queryClient = seeded()
    queryClient.setQueryData(['albums'], [])

    await invalidateAfter(queryClient, { type: 'renamePerson', personId: 'p', name: 'Emma' })

    expect(stale(queryClient, ['albums'])).toBe(true)
  })

  it.each<[Command, boolean]>([
    [{ type: 'unpin', pin: { kind: 'places' } }, true],
    [{ type: 'deleteAlbum', albumId: 'x' }, true],
    [{ type: 'mergePeople', personId: 'p', otherIds: ['q'] }, true],
    [{ type: 'renameAlbum', albumId: 'x', name: 'Summer' }, false],
  ])('refetches the pins when what they are of may change: %o', async (command, expected) => {
    const queryClient = seeded()
    queryClient.setQueryData(pinsQuery.queryKey, [])

    await invalidateAfter(queryClient, command)

    expect(stale(queryClient, ['pins'])).toBe(expected)
  })

  it('refetches the duplicates and the trash after a merge', async () => {
    const queryClient = seeded()
    queryClient.setQueryData(['duplicates'], [])
    queryClient.setQueryData(['trash'], [])

    await invalidateAfter(queryClient, { type: 'mergeDuplicates', groupId: 'g', assetIds: ['a'], keepAssetId: 'a' })

    expect([stale(queryClient, ['duplicates']), stale(queryClient, ['trash'])]).toEqual([true, true])
  })
})
